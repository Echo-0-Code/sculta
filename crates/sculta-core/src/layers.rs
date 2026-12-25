//! `layer()` and `mask()`: a material built up in layers, such as paint over steel, worn off at
//! the edges. The stack stays with the material until [`crate::Scene::finish_layers`] turns it
//! into one set of images.

pub use crate::layer_presets::{MASKS, MATERIALS};
use crate::export::linear_to_srgb;
use crate::mesh::{Material, PolyMesh};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct LayerStack {
    /// From the bottom up. The first is what the material was before.
    pub layers: Vec<Layer>,
    /// Width and height of the finished images.
    pub size: u32,
    /// What the images were made from; 0 before they are made.
    pub(crate) done: u64,
}

/// The size images get unless the script says otherwise.
pub const DEFAULT_ATLAS: u32 = 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    /// Display values, multiplied with the colour image if there is one.
    pub color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub opacity: f32,
    pub maps: Option<LayerMaps>,
    pub mask: Option<LayerMask>,
}

/// Images that repeat over the surface, without UVs.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerMaps {
    pub base_color: Option<Arc<[u8]>>,
    pub normal: Option<Arc<[u8]>>,
    pub orm: Option<Arc<[u8]>>,
    /// Model units one repeat covers across and up.
    pub tile: [f64; 2],
    /// Keep the images' pixels.
    pub nearest: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayerMask {
    /// One of [`MASKS`].
    pub name: String,
    pub invert: bool,
    /// More than 1 spreads the mask, less draws it back.
    pub amount: f32,
    /// How often its pattern repeats, against the usual 1.
    pub scale: f32,
    pub seed: u32,
}

impl Layer {
    /// The look of `mat`, as a layer.
    pub fn of(mat: &Material, name: &str) -> Self {
        let data = |t: &Option<crate::Texture>| t.as_ref().map(|t| Arc::clone(&t.data));
        let tex = [&mat.base_color_tex, &mat.normal_tex, &mat.metallic_roughness_tex];
        Self {
            name: name.to_string(),
            color: [mat.color[0], mat.color[1], mat.color[2]],
            metallic: mat.metallic,
            roughness: mat.roughness,
            opacity: 1.0,
            maps: tex.iter().any(|t| t.is_some()).then(|| LayerMaps {
                base_color: data(tex[0]),
                normal: data(tex[1]),
                orm: data(tex[2]),
                tile: mat.tile.unwrap_or([1.0; 2]),
                nearest: tex[0].as_ref().is_some_and(|t| t.sampler[0] == 9728),
            }),
            mask: None,
        }
    }

    /// A material known by name.
    pub fn preset(name: &str) -> Option<Self> {
        let (_, color, metallic, roughness) = *MATERIALS.iter().find(|m| m.0 == name)?;
        let color = color.map(linear_to_srgb);
        Some(Self { name: name.to_string(), color, metallic, roughness, opacity: 1.0, maps: None, mask: None })
    }
}

impl PolyMesh {
    fn layerable<'a>(&'a mut self, only: Option<&'a str>) -> impl Iterator<Item = &'a mut Material> {
        self.materials.iter_mut().filter(move |m| only.is_none_or(|name| m.name == name))
    }

    /// Lay `layer` over every material, or the one called `only`.
    pub fn add_layer(&mut self, layer: &Layer, size: Option<u32>, only: Option<&str>) -> Result<(), String> {
        if self.materials.is_empty() {
            self.materials.push(Material::default());
        }
        if self.layerable(only).next().is_none() {
            return Err(format!("there is no material '{}'", only.unwrap_or_default()));
        }
        for mat in self.layerable(only) {
            let mut stack = match mat.layers.take() {
                Some(stack) => Arc::unwrap_or_clone(stack),
                None => LayerStack { layers: vec![Layer::of(mat, &mat.name)], size: DEFAULT_ATLAS, done: 0 },
            };
            stack.layers.push(layer.clone());
            stack.size = size.unwrap_or(stack.size);
            mat.set_layers(stack);
        }
        Ok(())
    }

    /// Show the topmost layer only where `mask` says.
    pub fn mask_layer(&mut self, mask: &LayerMask, only: Option<&str>) -> Result<(), String> {
        let mut masked = false;
        for mat in self.layerable(only) {
            let Some(stack) = mat.layers.take() else { continue };
            let mut stack = Arc::unwrap_or_clone(stack);
            if let Some(top) = stack.layers.last_mut().filter(|top| top.mask.is_none()) {
                top.mask = Some(mask.clone());
                masked = true;
            }
            mat.set_layers(stack);
        }
        if masked {
            Ok(())
        } else {
            Err("there is no layer to mask: put mask() right after its layer(), one for each".to_string())
        }
    }
}

/// An RGB image, `size` texels square, as a PNG file.
#[cfg(feature = "layers")]
pub(crate) fn rgb_png(rgb: &[u8], size: u32) -> Result<Arc<[u8]>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgb, size, size, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out.into())
}

impl Material {
    /// Until its images are made, a layered material looks like its topmost layer that covers all.
    fn set_layers(&mut self, mut stack: LayerStack) {
        stack.done = 0;
        if let Some(l) = stack.layers.iter().rev().find(|l| l.mask.is_none() && l.maps.is_none()).or(stack.layers.first()) {
            self.color = [l.color[0], l.color[1], l.color[2], self.color[3]];
            (self.metallic, self.roughness) = (l.metallic, l.roughness);
        }
        (self.base_color_tex, self.normal_tex, self.metallic_roughness_tex, self.occlusion_tex) = (None, None, None, None);
        self.tile = None;
        self.layers = Some(Arc::new(stack));
    }
}

#[cfg(not(feature = "layers"))]
impl crate::Scene {
    /// Make the images of layered materials, which this build cannot. Returns what the author should know.
    pub fn finish_layers(&mut self) -> Result<Vec<String>, String> {
        let layered = self.placed_nodes().any(|n| n.mesh.materials.iter().any(|m| m.layers.is_some()));
        let note = "layer() materials show one flat colour here: this build cannot bake their images; use the native sculta";
        Ok(layered.then(|| note.to_string()).into_iter().collect())
    }
}
