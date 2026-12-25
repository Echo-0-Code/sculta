//! `decal()`, `lettering()`, `line()` and `paint(texture=true)`: layers that cover one place of
//! the surface. They stay with the material like every layer, move with the part, and add no faces.

use crate::layers::{Layer, LayerStack, DEFAULT_ATLAS};
use crate::math::Vec3;
use crate::mesh::{Material, PolyMesh};
use crate::paint::{surface_frame, Shape2d};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Stamp { art: Art, places: Vec<Place> },
    Line { width: f64, paths: Vec<Vec<Vec3>> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Art {
    /// A PNG or JPEG file. `fit` keeps its proportions inside the place, otherwise it fills it.
    Image { data: Arc<[u8]>, fit: bool },
    /// The place is one capital letter high and wide; the text spreads from its middle.
    Text { text: String, font: Option<Arc<[u8]>> },
    /// The place is one unit of the shape in each direction.
    Shape(Shape2d),
}

/// Where a stamp lies: its middle, and from there to its right edge, its top, and as far as it
/// reaches out from the surface and into it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub center: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub out: Vec3,
}

impl Place {
    /// On the first surface that looking along `dir` through `at` meets. `half` is half the
    /// width, height and depth.
    pub fn on(mesh: &PolyMesh, at: Vec3, dir: Vec3, up: Vec3, rot_deg: f64, half: [f64; 3]) -> Result<Self, String> {
        let (center, [right, up, out]) = surface_frame(mesh, at, dir, up, rot_deg)?;
        Ok(Self { center, right: right * half[0], up: up * half[1], out: out * half[2] })
    }

    /// `p` in this place's own measure: -1 to 1 across, up and out.
    pub(crate) fn local(&self, p: Vec3) -> [f64; 3] {
        self.local_dir(p - self.center)
    }

    pub(crate) fn local_dir(&self, d: Vec3) -> [f64; 3] {
        let det = self.right.dot(self.up.cross(self.out));
        if det.abs() < 1e-300 {
            return [f64::MAX; 3];
        }
        [d.dot(self.up.cross(self.out)), d.dot(self.out.cross(self.right)), d.dot(self.right.cross(self.up))].map(|v| v / det)
    }

    /// The direction the art faces.
    pub(crate) fn normal(&self) -> Vec3 {
        let n = self.right.cross(self.up).normalized();
        if n.dot(self.out) < 0.0 { -n } else { n }
    }

    fn moved(&mut self, point: &impl Fn(Vec3) -> Vec3) {
        let zero = point(Vec3::ZERO);
        for axis in [&mut self.right, &mut self.up, &mut self.out] {
            *axis = point(*axis) - zero;
        }
        self.center = point(self.center);
    }
}

impl Mark {
    fn moved(&mut self, point: &impl Fn(Vec3) -> Vec3) {
        match self {
            Mark::Stamp { places, .. } => places.iter_mut().for_each(|p| p.moved(point)),
            Mark::Line { width, paths } => {
                let zero = point(Vec3::ZERO);
                let grown: f64 = [Vec3::X, Vec3::Y, Vec3::Z].iter().map(|a| (point(*a) - zero).len()).product();
                *width *= grown.cbrt();
                paths.iter_mut().flatten().for_each(|p| *p = point(*p));
            }
        }
    }

    /// Whether the two differ at most in where they are.
    fn same_art(&self, other: &Self) -> bool {
        match (self, other) {
            (Mark::Stamp { art, .. }, Mark::Stamp { art: b, .. }) => art == b,
            (Mark::Line { width, .. }, Mark::Line { width: b, .. }) => (width - b).abs() <= 1e-9 * width.abs(),
            _ => false,
        }
    }

    fn add_places(&mut self, other: &Self) {
        match (self, other) {
            (Mark::Stamp { places, .. }, Mark::Stamp { places: more, .. }) => {
                let new: Vec<Place> = more.iter().filter(|p| !places.contains(p)).copied().collect();
                places.extend(new);
            }
            (Mark::Line { paths, .. }, Mark::Line { paths: more, .. }) => {
                let new: Vec<_> = more.iter().filter(|p| !paths.contains(p)).cloned().collect();
                paths.extend(new);
            }
            _ => {}
        }
    }

    /// Whether a face with these corners can show some of it. May say yes to one just beside it.
    fn may_touch(&self, corners: &[Vec3], normal: Vec3) -> bool {
        match self {
            Mark::Stamp { art, places } => places.iter().any(|place| {
                // How far lettering goes sideways is known only once it is drawn.
                let reach = match art {
                    Art::Text { text, .. } => {
                        let lines = text.lines().count().max(1) as f64;
                        [text.lines().map(|l| l.chars().count()).max().unwrap_or(1) as f64 * 1.5, lines * 2.0, 1.0]
                    }
                    Art::Shape(shape) => [shape.extent(), shape.extent(), 1.0],
                    Art::Image { .. } => [1.0; 3],
                };
                let local: Vec<[f64; 3]> = corners.iter().map(|p| place.local(*p)).collect();
                normal.dot(place.normal()) > FACING
                    && (0..3).all(|k| local.iter().any(|p| p[k] >= -reach[k]) && local.iter().any(|p| p[k] <= reach[k]))
            }),
            Mark::Line { width, paths } => {
                let low = corners.iter().fold(corners[0], |a, b| a.min(*b));
                let high = corners.iter().fold(corners[0], |a, b| a.max(*b));
                paths.iter().flat_map(|p| p.windows(2)).any(|ends| {
                    let around = (ends[1] - ends[0]).len() * 0.5 + width;
                    let around = Vec3::new(around, around, around);
                    let (a, b) = (ends[0].min(ends[1]) - around, ends[0].max(ends[1]) + around);
                    a.x <= high.x && a.y <= high.y && a.z <= high.z && b.x >= low.x && b.y >= low.y && b.z >= low.z
                })
            }
        }
    }
}

/// A stamp shows on surfaces turned towards it by at least this (cosine).
pub(crate) const FACING: f64 = 0.15;

/// A smooth curve through `points`.
pub fn smooth_path(points: &[Vec3]) -> Vec<Vec3> {
    const STEPS: usize = 12;
    let at = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
    let mut out = Vec::new();
    for i in 0..points.len().saturating_sub(1) as isize {
        let [a, b, c, d] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
        for s in 0..STEPS {
            let t = s as f64 / STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            out.push((b * 2.0 + (c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t2 + (b * 3.0 - a - c * 3.0 + d) * t3) * 0.5);
        }
    }
    out.extend(points.last());
    out
}

impl PolyMesh {
    /// Lay a mark over the materials it reaches, or the one called `only`.
    pub fn add_mark(&mut self, layer: &Layer, size: Option<u32>, only: Option<&str>) -> Result<(), String> {
        let Some(mark) = &layer.mark else { return Err("not a mark".to_string()) };
        if self.materials.is_empty() {
            self.materials.push(Material::default());
        }
        let mut reached = vec![false; self.materials.len()];
        for (i, f) in self.faces.iter().enumerate() {
            let Some(done) = reached.get_mut(usize::from(f.mat_id)) else { continue };
            let corners: Vec<Vec3> = f.verts.iter().map(|v| self.verts[*v]).collect();
            *done = *done || mark.may_touch(&corners, self.face_normal(i));
        }
        let mut any = false;
        for (mat, reached) in self.materials.iter_mut().zip(reached) {
            if reached && only.is_none_or(|name| mat.name == name) {
                any = true;
                mat.push_layer(layer, size);
            }
        }
        match (any, only) {
            (true, _) => Ok(()),
            (false, Some(name)) => Err(format!("it does not reach the material '{name}'")),
            (false, None) => Err("it does not reach the surface".to_string()),
        }
    }

    /// Take the marks along when the part moves.
    pub(crate) fn move_marks(&mut self, point: impl Fn(Vec3) -> Vec3) {
        for m in &mut self.materials {
            let Some(stack) = m.layers.as_mut().filter(|s| s.layers.iter().any(|l| l.mark.is_some())) else { continue };
            Arc::make_mut(stack).layers.iter_mut().filter_map(|l| l.mark.as_mut()).for_each(|mark| mark.moved(&point));
        }
    }
}

impl Material {
    pub(crate) fn push_layer(&mut self, layer: &Layer, size: Option<u32>) {
        let mut stack = match self.layers.take() {
            Some(stack) => Arc::unwrap_or_clone(stack),
            None => LayerStack { layers: vec![Layer::of(self, &self.name)], size: DEFAULT_ATLAS, done: 0 },
        };
        stack.layers.push(layer.clone());
        stack.size = size.unwrap_or(stack.size);
        self.set_layers(stack);
    }

    /// Whether `other` is this material, or became it by taking over the places of its marks.
    /// Copies of one marked part stay one material this way.
    pub(crate) fn merge(&mut self, other: &Self) -> bool {
        if self == other {
            return true;
        }
        let (Some(mine), Some(theirs)) = (&self.layers, &other.layers) else { return false };
        let alike = mine.layers.len() == theirs.layers.len()
            && mine.size == theirs.size
            && mine.layers.iter().zip(&theirs.layers).all(|(a, b)| match (&a.mark, &b.mark) {
                (Some(x), Some(y)) => x.same_art(y) && Layer { mark: None, ..a.clone() } == Layer { mark: None, ..b.clone() },
                _ => a == b,
            });
        // Finished images hold the marks of one of them only, so both start over.
        let mut plain = [self.clone(), other.clone()];
        plain.iter_mut().for_each(|m| m.set_layers(LayerStack::clone(mine)));
        if !alike || plain[0] != plain[1] {
            return false;
        }
        let mut stack = LayerStack::clone(mine);
        for (a, b) in stack.layers.iter_mut().zip(&theirs.layers) {
            if let (Some(a), Some(b)) = (&mut a.mark, &b.mark) {
                a.add_places(b);
            }
        }
        self.set_layers(stack);
        true
    }
}
