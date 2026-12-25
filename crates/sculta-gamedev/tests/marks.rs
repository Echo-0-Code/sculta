//! `decal()`, `lettering()`, `line()` and `paint(texture=true)`: what lies where on the surface.
#![allow(clippy::unwrap_used, reason = "tests")]

use image::{ImageEncoder, RgbImage};
use sculta_core::math::Vec3;
use sculta_core::{PolyMesh, Scene};
use sculta_lang::{eval_script, Dialect};

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255; 3];
const BOX: &str = "p = box(1) | mat(\"m\", color=(0.5, 0.5, 0.5)) | unwrap()";

/// Red and green above blue and white.
fn logo() -> Vec<u8> {
    let rgb: Vec<u8> = (0..64 * 64).flat_map(|i| [[RED, GREEN], [BLUE, WHITE]][i / 64 / 32][i % 64 / 32]).collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(&rgb, 64, 64, image::ExtendedColorType::Rgb8).unwrap();
    png
}

fn run(script: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    scene.insert_asset("logo.png", logo());
    eval_script(&mut scene, Dialect::Pipe, script).map(|_| scene)
}

/// Reads the colour a part shows at points of its surface.
struct Look {
    mesh: PolyMesh,
    images: Vec<Option<RgbImage>>,
}

impl Look {
    fn at_part(scene: &Scene, part: &str) -> Self {
        let mesh = PolyMesh::clone(scene.get_part(part).unwrap());
        let read = |m: &sculta_core::Material| m.base_color_tex.as_ref().map(|t| image::load_from_memory(&t.data).unwrap().to_rgb8());
        Self { images: mesh.materials.iter().map(read).collect(), mesh }
    }

    fn new(script: &str) -> Self {
        Self::at_part(&run(script).unwrap_or_else(|e| panic!("{script}: {e}")), "p")
    }

    /// The pixel at `p`, on the face nearest to it.
    fn color(&self, p: Vec3) -> [u8; 3] {
        self.find(p).0
    }

    /// The pixel at `p`, and its UV.
    fn find(&self, p: Vec3) -> ([u8; 3], [f64; 2]) {
        let mut best = (f64::MAX, ([0; 3], [0.0; 2]));
        for f in &self.mesh.faces {
            for i in 1..f.verts.len() - 1 {
                let k = [0, i, i + 1];
                let [a, b, c] = k.map(|k| self.mesh.verts[f.verts[k]]);
                let n = (b - a).cross(c - a);
                let area = n.dot(n);
                let q = p - n * ((p - a).dot(n) / area);
                let w = [(c - b).cross(q - b).dot(n) / area, (a - c).cross(q - c).dot(n) / area, (b - a).cross(q - a).dot(n) / area];
                let off = (p - q).len() + w.iter().map(|w| (-w).max(0.0)).sum::<f64>();
                if off < best.0 {
                    let Some(image) = &self.images[usize::from(f.mat_id)] else { continue };
                    let uv = [0, 1].map(|x| (0..3).map(|j| f64::from(f.uvs[k[j]][x]) * w[j]).sum::<f64>());
                    let pixel = |v: f64, n: u32| ((v * f64::from(n)) as i64).clamp(0, i64::from(n) - 1) as u32;
                    best = (off, (image.get_pixel(pixel(uv[0], image.width()), pixel(1.0 - uv[1], image.height())).0, uv));
                }
            }
        }
        best.1
    }
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12)
}

/// Each side of a box: the way to look at it, and what is up and right from there.
const SIDES: [([f64; 3], [f64; 3], [f64; 3]); 6] = [
    ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
    ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
];

#[test]
fn a_logo_and_a_sentence_are_sharp_and_unmirrored_on_every_side_without_new_faces() {
    let faces = Look::new(&format!("{BOX} | layer(\"steel\", atlas=128)")).mesh.faces.len();
    for (dir, up, right) in SIDES {
        let [d, u, r] = [dir, up, right].map(Vec3::from_array);
        let look = Look::new(&format!(
            "{BOX} | decal(\"logo.png\", at=(0, 0, 0), dir={dir:?}, size=0.4)
             p = p | lettering(\"LLLLLL\", at=({}, {}, {}), dir={dir:?}, size=0.1, color=(0, 0, 0))",
            u.x * 0.35, u.y * 0.35, u.z * 0.35
        ).replace('[', "(").replace(']', ")"));
        assert_eq!(look.mesh.faces.len(), faces);
        let color = |x: f64, y: f64| look.color(d * -0.5 + r * x + u * y);
        // Six texels wide, the middle of the logo already shows its full colours on both sides.
        for (x, y, want) in [(-0.012, 0.012, RED), (0.012, 0.012, GREEN), (-0.012, -0.012, BLUE), (0.012, -0.012, WHITE)] {
            for far in [1.0, 15.0] {
                assert!(close(color(x * far, y * far), want), "{dir:?} {x} {y}: {:?}", color(x * far, y * far));
            }
        }
        // An L has its foot below and to the right of the stem, so more ink low than high.
        let row = |y: f64| (0..400).filter(|i| color(f64::from(*i) * 0.002 - 0.4, 0.35 + y)[0] < 60).count();
        let (high, low) = (row(0.03), row(-0.045));
        assert!(high > 20 && low > high * 2, "{dir:?}: {high} {low}");
        let ink: Vec<bool> = (0..400).map(|i| color(f64::from(i) * 0.002 - 0.4, 0.38)[0] < 60).collect();
        let foot: Vec<bool> = (0..400).map(|i| color(f64::from(i) * 0.002 - 0.4, 0.305)[0] < 60).collect();
        let first = |row: &[bool]| row.iter().position(|b| *b).unwrap() as i64;
        let last = |row: &[bool]| row.iter().rposition(|b| *b).unwrap() as i64;
        assert!((first(&ink) - first(&foot)).abs() < 5 && last(&foot) - last(&ink) > 10, "{dir:?}: mirrored");
    }
}

#[test]
fn a_line_has_no_gap_at_uv_seams_and_edges() {
    // Round a cylinder, over every seam its unwrapping has.
    let ring: Vec<String> = (0..=8).map(|i| (f64::from(i) * 45.0).to_radians()).map(|a| format!("({}, {}, 0.1)", 0.5 * a.cos(), 0.5 * a.sin())).collect();
    let look = Look::new(&format!(
        "p = cylinder(r=0.5, h=1, segs=32) | mat(\"m\", color=(0, 0, 1)) | unwrap() | line([{}], width=0.04, color=(1, 0, 0))",
        ring.join(", ")
    ));
    let mut seams = 0;
    let mut before = look.find(Vec3::new(0.5, 0.0, 0.1)).1;
    for i in 0..2000 {
        let a = f64::from(i) * std::f64::consts::TAU / 2000.0;
        let at = |z: f64| Vec3::new(a.cos() * 0.5, a.sin() * 0.5, z);
        let (color, uv) = look.find(at(0.1));
        assert!(close(color, RED), "gap at {a}: {color:?}");
        assert!(close(look.color(at(0.14)), BLUE) && close(look.color(at(0.06)), BLUE), "too wide at {a}");
        seams += usize::from((uv[0] - before[0]).hypot(uv[1] - before[1]) > 0.05);
        before = uv;
    }
    assert!(seams > 0);

    // From one side of a box over the top to the other, given only by its ends and one point between.
    let look = Look::new(&format!("{BOX} | line([(-0.5, 0, 0), (0, 0, 0.5), (0.5, 0, 0)], width=0.04, color=(1, 0, 0))"));
    for i in 0..=1000 {
        let t = f64::from(i) * 0.002;
        let p = if t < 0.5 { (-0.5, t) } else if t < 1.5 { (t - 1.0, 0.5) } else { (0.5, 2.0 - t) };
        assert!(close(look.color(Vec3::new(p.0, 0.0, p.1)), RED), "gap at {p:?}");
    }
}

#[test]
fn marks_go_where_the_part_goes() {
    let marked = format!("{BOX} | decal(\"logo.png\", at=(0, -0.5, 0), size=0.4)");
    let look = Look::new(&format!("{marked} | rotate(0, 0, 90) | scale(2, 2, 2) | move(5, 0, 0)"));
    // The front now looks along +X, and right on it is +Y.
    for (y, z, want) in [(-0.2, 0.2, RED), (0.2, 0.2, GREEN), (-0.2, -0.2, BLUE), (0.2, -0.2, WHITE)] {
        assert!(close(look.color(Vec3::new(6.0, y, z)), want), "{y} {z}: {:?}", look.color(Vec3::new(6.0, y, z)));
    }
    // Copies share one material, and each has its mark.
    let look = Look::new(&format!("{marked} | array(3, step=(2, 0, 0))"));
    assert_eq!(look.mesh.materials.len(), 1);
    for i in 0..3 {
        assert!(close(look.color(Vec3::new(f64::from(i) * 2.0 + 0.1, -0.5, 0.1)), GREEN), "copy {i}");
    }
}

#[test]
fn marks_take_masks_anchors_and_painted_shapes() {
    let share = |script: &str| {
        let look = Look::new(script);
        let hits = (0..1600).filter(|i| {
            let (x, z) = (f64::from(i % 40) * 0.01 - 0.195, f64::from(i / 40) * 0.01 - 0.195);
            !close(look.color(Vec3::new(x, -0.5, z)), [128; 3])
        });
        hits.count() as f64 / 1600.0
    };
    let whole = share(&format!("{BOX} | decal(\"logo.png\", at=(0, -0.5, 0), size=0.4)"));
    let worn = share(&format!("{BOX} | decal(\"logo.png\", at=(0, -0.5, 0), size=0.4) | mask(\"paint_chips\", scale=0.5)"));
    assert!(whole > 0.99 && (0.01..0.5).contains(&worn), "{whole} {worn}");

    let anchored = Look::new(&format!("{BOX} | decal_anchor(\"a\", size=(0.4, 0.4), at=(0.5, 0, 0), normal=(1, 0, 0), up=(0, 0, 1)) | decal(\"logo.png\", anchor=\"a\")"));
    assert!(close(anchored.color(Vec3::new(0.5, -0.1, 0.1)), RED) && close(anchored.color(Vec3::new(0.5, 0.1, 0.1)), GREEN));

    let dot = format!("{BOX} | paint(\"ring\", at=(0, -0.5, 0), size=0.4, width=0.1, color=(1, 0, 0), texture=true)");
    let look = Look::new(&dot);
    assert_eq!(look.mesh.faces.len(), Look::new(&format!("{BOX} | layer(\"steel\", atlas=128)")).mesh.faces.len());
    assert!(close(look.color(Vec3::new(0.15, -0.5, 0.0)), RED) && close(look.color(Vec3::new(0.0, -0.5, 0.0)), [128; 3]));
    assert!(close(look.color(Vec3::new(0.15, 0.5, 0.0)), [128; 3]), "shows on the back");
}

#[test]
fn mistakes_are_errors_or_notes() {
    let error = |ops: &str| run(&format!("{BOX} | {ops}")).err().unwrap_or_else(|| panic!("must fail: {ops}"));
    assert!(error("decal(\"none.png\", at=(0, 0, 0), size=1)").contains("none.png"));
    assert!(error("decal(\"logo.png\", at=(0, 0, 0))").contains("size= is missing"));
    assert!(error("decal(\"logo.png\", at=(3, 0, 0), size=1)").contains("misses the mesh"));
    assert!(error("decal(\"logo.png\", anchor=\"b\")").contains("no decal_anchor 'b'"));
    assert!(error("lettering(\"A\", at=(0, 0, 0), font=\"logo.png\")").contains("not a usable font"));
    assert!(error("line([(5, 5, 5), (6, 6, 6)])").contains("does not reach the surface"));
    assert!(error("paint(\"dot\", at=(0, 0, 0), size=0.1, mat=\"x\", texture=true)").contains("mat="));

    let tiny = format!("{BOX} | lettering(\"tiny\", at=(0, 0, 0), size=0.01)");
    let notes = eval_script(&mut Scene::new(), Dialect::Pipe, &tiny).unwrap().warnings.join("\n");
    assert!(notes.contains("hard to read"), "{notes}");
}
