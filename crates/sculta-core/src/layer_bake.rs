//! Turns `layer()` stacks into images, with TextureCraft's baker and layer compositor.

use crate::export::srgb_to_linear;
use crate::layers::{Layer, LayerStack};
use crate::mesh::{Face, Material, PolyMesh, Texture, TextureAlpha};
use crate::scene::Scene;
use crate::shape_mesh::{shape_mesh, uv_overlap, uv_problem};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use texturecraft_bake::{bake, BakeRequest, Progress};
use texturecraft_compose::{all_tiles, composite_tiles, BakedMaps, Composite, ImageRes, ImageStore, Inputs};
use texturecraft_core as tc;
use texturecraft_core::{BakedMap, Channel, EffectKind, Projection, Source};
use texturecraft_geom::{Bvh, Mesh, UvGBuffer};
use texturecraft_texel::DilationMap;

const CHANNELS: [Channel; 5] =
    [Channel::BaseColor, Channel::AmbientOcclusion, Channel::Roughness, Channel::Metallic, Channel::Normal];
const MARK_CHANNELS: [Channel; 3] = [Channel::BaseColor, Channel::Roughness, Channel::Metallic];
/// Texels between the charts of two parts.
const PADDING: u32 = 16;
/// Smooth, and never past the border: charts may touch it, and a repeating image would mix the
/// opposite side into them.
const ATLAS_SAMPLER: [u16; 4] = [9729, 9987, 33071, 33071];

/// Parts that wear one layered material, and share its images.
struct Group {
    material: String,
    stack: Arc<LayerStack>,
    meshes: Vec<Arc<PolyMesh>>,
}

impl Group {
    fn wears(&self, m: &Material) -> bool {
        m.name == self.material
            && m.layers.as_ref().is_some_and(|s| s.layers == self.stack.layers && s.size == self.stack.size)
    }

    fn in_atlas(&self) -> impl Fn(&PolyMesh, &Face) -> bool + '_ {
        |mesh, face| mesh.materials.get(usize::from(face.mat_id)).is_some_and(|m| self.wears(m))
    }

    /// What the images depend on besides the stack, which is reset when it changes. Never 0.
    fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for mesh in &self.meshes {
            mesh.verts.iter().for_each(|v| [v.x, v.y, v.z].map(f64::to_bits).hash(&mut h));
            mesh.smooth_angle_deg.map(f64::to_bits).hash(&mut h);
            for f in &mesh.faces {
                (f.verts.as_slice(), self.in_atlas()(mesh, f)).hash(&mut h);
                f.uvs.iter().flatten().for_each(|v| v.to_bits().hash(&mut h));
            }
        }
        h.finish().max(1)
    }
}

impl Scene {
    /// Make the images of layered materials. Parts with the same one share a single set.
    /// Returns what the script's author should know.
    pub fn finish_layers(&mut self) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        for mut group in self.layered_groups() {
            let old = group.meshes.clone();
            let fail = |e: String| format!("layers of '{}': {e}", group.material);
            if group.stack.done == group.fingerprint() {
                continue;
            }
            for mesh in &group.meshes {
                if let Some(problem) = uv_problem(mesh, group.in_atlas()) {
                    return Err(fail(format!("part '{}' {problem}", self.name_of(mesh))));
                }
            }
            if group.meshes.len() > 1 {
                group.meshes = pack(&group);
            }
            let refs: Vec<&PolyMesh> = group.meshes.iter().map(Arc::as_ref).collect();
            let mesh = shape_mesh(&refs, group.in_atlas()).map_err(fail)?;
            let shared = uv_overlap(&mesh);
            if shared > 0.01 {
                notes.push(fail(format!(
                    "{:.0}% of the texture belongs to more than one face, so those faces show each other's layers; unwrap() gives each its own place",
                    shared * 100.0
                )));
            }
            let stack = Arc::new(LayerStack { done: group.fingerprint(), ..(*group.stack).clone() });
            let images = match kept(&stack) {
                Some(images) => images,
                None => {
                    let (images, said) = compose(&stack, &mesh).map_err(fail)?;
                    notes.extend(said.into_iter().map(fail));
                    keep(&stack, &images);
                    images
                }
            };
            for (old, mesh) in old.iter().zip(&group.meshes) {
                let mut mesh = PolyMesh::clone(mesh);
                for m in mesh.materials.iter_mut().filter(|m| group.wears(m)) {
                    wear(m, &stack, &images);
                }
                self.replace_mesh(old, mesh);
            }
        }
        Ok(notes)
    }

    fn layered_groups(&self) -> Vec<Group> {
        let helpers = self.consumed_helper_names();
        let mut groups: Vec<Group> = Vec::new();
        for node in self.placed_nodes().filter(|n| !helpers.contains(&n.name)) {
            let used: BTreeSet<u16> = node.mesh.faces.iter().map(|f| f.mat_id).collect();
            for m in used.into_iter().filter_map(|id| node.mesh.materials.get(usize::from(id))) {
                let Some(stack) = &m.layers else { continue };
                let at = groups.iter().position(|g| g.wears(m)).unwrap_or_else(|| {
                    groups.push(Group { material: m.name.clone(), stack: Arc::clone(stack), meshes: Vec::new() });
                    groups.len() - 1
                });
                // A part added to a finished group has to be baked with it.
                if groups[at].stack.done != stack.done {
                    groups[at].stack = Arc::new(LayerStack { done: 0, ..(**stack).clone() });
                }
                if !groups[at].meshes.iter().any(|seen| Arc::ptr_eq(seen, node.mesh)) {
                    groups[at].meshes.push(Arc::clone(node.mesh));
                }
            }
        }
        groups
    }

    fn name_of(&self, mesh: &Arc<PolyMesh>) -> String {
        self.placed_nodes().find(|n| Arc::ptr_eq(n.mesh, mesh)).map_or_else(String::new, |n| n.name.to_string())
    }
}

/// Images made by this process, so that running a script again only bakes what changed.
static KEPT: Mutex<Vec<(Arc<LayerStack>, Images)>> = Mutex::new(Vec::new());

fn kept(stack: &Arc<LayerStack>) -> Option<Images> {
    let list = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    list.iter().find(|(s, _)| s == stack).map(|(_, images)| images.clone())
}

fn keep(stack: &Arc<LayerStack>, images: &Images) {
    let mut list = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if list.len() == 16 {
        list.remove(0);
    }
    list.push((Arc::clone(stack), images.clone()));
}

/// Images by glTF use, as PNG files.
#[derive(Clone)]
struct Images {
    base_color: Arc<[u8]>,
    orm: Arc<[u8]>,
    normal: Option<Arc<[u8]>>,
}

fn wear(m: &mut Material, stack: &Arc<LayerStack>, images: &Images) {
    let texture = |map: &str, data: &Arc<[u8]>| Texture {
        name: format!("{}_{map}", m.name),
        mime: "image/png",
        data: Arc::clone(data),
        sampler: ATLAS_SAMPLER,
        alpha: TextureAlpha::Opaque,
    };
    let orm = texture("orm", &images.orm);
    let (base, normal) = (texture("basecolor", &images.base_color), images.normal.as_ref().map(|n| texture("normal", n)));
    (m.base_color_tex, m.normal_tex) = (Some(base), normal);
    (m.metallic_roughness_tex, m.occlusion_tex) = (Some(orm.clone()), Some(orm));
    m.color = [1.0, 1.0, 1.0, m.color[3]];
    (m.metallic, m.roughness) = (1.0, 1.0);
    m.layers = Some(Arc::clone(stack));
}

/// Put the texture of each part beside the others, all at one scale.
fn pack(group: &Group) -> Vec<Arc<PolyMesh>> {
    struct Sheet {
        low: [f32; 2],
        size: [f32; 2],
        at: [f32; 2],
    }
    let picked = group.in_atlas();
    let mut sheets: Vec<Sheet> = group
        .meshes
        .iter()
        .map(|mesh| {
            let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
            let (mut surface, mut used) = (0.0f64, 0.0f64);
            for f in mesh.faces.iter().filter(|f| picked(mesh, f)) {
                for uv in &f.uvs {
                    low = [low[0].min(uv[0]), low[1].min(uv[1])];
                    high = [high[0].max(uv[0]), high[1].max(uv[1])];
                }
                for i in 1..f.verts.len() - 1 {
                    let [a, b, c] = [0, i, i + 1].map(|k| mesh.verts[f.verts[k]]);
                    surface += (b - a).cross(c - a).len();
                    let [a, b, c] = [0, i, i + 1].map(|k| f.uvs[k].map(f64::from));
                    used += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
                }
            }
            let scale = (surface / used.max(1e-12)).sqrt().max(1e-9) as f32;
            Sheet { low, size: [0, 1].map(|k| (high[k] - low[k]).max(1e-6) * scale), at: [0.0; 2] }
        })
        .collect();

    // Rows of sheets, the tallest first, as wide as makes the whole most nearly square.
    let mut order: Vec<usize> = (0..sheets.len()).collect();
    order.sort_by(|a, b| sheets[*b].size[1].total_cmp(&sheets[*a].size[1]));
    let place = |sheets: &mut [Sheet], width: f32| {
        let (mut x, mut y, mut row, mut side) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for &i in &order {
            let [w, h] = sheets[i].size;
            if x > 0.0 && x + w > width {
                (x, y, row) = (0.0, y + row, 0.0);
            }
            sheets[i].at = [x, y];
            (x, row) = (x + w, row.max(h));
            side = side.max(x).max(y + h);
        }
        side
    };
    let area: f32 = sheets.iter().map(|s| s.size[0] * s.size[1]).sum();
    let widths = (0..24).map(|i| area.sqrt() * (0.8 + 0.1 * i as f32));
    let best = widths.map(|w| (place(&mut sheets, w), w)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(1.0, |b| b.1);
    let side = place(&mut sheets, best);

    let gap = 0.5 * (PADDING / 2) as f32 / group.stack.size as f32;
    let packed = group.meshes.iter().zip(&sheets).map(|(mesh, sheet)| {
        let mut mesh = PolyMesh::clone(mesh);
        let ids: Vec<bool> = mesh.faces.iter().map(|f| picked(&mesh, f)).collect();
        for f in mesh.faces.iter_mut().zip(ids).filter(|(_, id)| *id).map(|(f, _)| f) {
            let scale = sheet.size.map(|s| s / side - 2.0 * gap);
            let span = |k: usize| sheet.size[k].max(1e-9);
            for uv in &mut f.uvs {
                for k in 0..2 {
                    // `size` is the sheet's span in UV times its scale, so undo that scale here.
                    let along = (uv[k] - sheet.low[k]) / span(k);
                    uv[k] = sheet.at[k] / side + gap + along * scale[k];
                }
            }
        }
        Arc::new(mesh)
    });
    packed.collect()
}

fn compose(stack: &LayerStack, mesh: &Mesh) -> Result<(Images, Vec<String>), String> {
    let size = stack.size;
    let gbuf = UvGBuffer::try_new(mesh, 0, size, size).map_err(|e| e.to_string())?;
    let mut notes = Vec::new();
    let bounds = mesh.bounds();
    let radius = ((bounds.1 - bounds.0).length() * 0.5).max(1e-6);

    let mut project = tc::Project::new("layers", "mesh");
    let mut set = tc::TextureSet::new("layers", 0, size);
    set.channels = CHANNELS.iter().map(|c| (*c, tc::ChannelFormat::default_for(*c))).collect();
    project.texture_sets = vec![set];
    let mut images = ImageStore::default();
    // Shade from the shape goes under everything.
    let mut wanted = BTreeSet::from([BakedMap::AmbientOcclusion]);
    let mut has_normal = false;
    for (n, layer) in stack.layers.iter().enumerate() {
        let id = project.alloc_id();
        let mut what = fill(n, layer, radius, &mut images)?;
        // A mark is colour on the surface that is there, and keeps its bumps.
        let channels = if layer.mark.is_some() { &MARK_CHANNELS[..] } else { &CHANNELS[..] };
        let mut cover = None;
        if let Some(mark) = &layer.mark {
            let drawn = crate::mark_bake::draw(layer, mark, mesh, &gbuf)?;
            notes.extend(drawn.notes);
            let mut add = |what: &str, texels: Vec<[f32; 4]>| {
                let name = format!("{n}_{what}");
                images.insert(name.clone(), Arc::new(ImageRes::new(size, size, texels, false)));
                Source::image(name)
            };
            cover = Some(add("cover", drawn.cover.iter().map(|c| [*c, *c, *c, 1.0]).collect()));
            let tint = layer.color.map(srgb_to_linear);
            let color = drawn.color.iter().map(|c| [c[0] * tint[0], c[1] * tint[1], c[2] * tint[2], 1.0]);
            what.sources.insert(Channel::BaseColor, add("color", color.collect()));
            what.sources.retain(|c, _| MARK_CHANNELS.contains(c));
            (what.projection, what.sampling.filtering) = (Projection::default(), tc::Filtering::Nearest);
        }
        let mut made = tc::Layer::new(id, layer.name.as_str(), tc::LayerKind::Fill(what), channels);
        made.channels.values_mut().for_each(|c| c.opacity = layer.opacity);
        has_normal |= layer.maps.as_ref().is_some_and(|m| m.normal.is_some());
        made.mask = mask(layer, &mut project, &mut wanted)?;
        if let Some(source) = cover {
            let sampling = tc::Sampling { filtering: tc::Filtering::Nearest, ..Default::default() };
            let kind = EffectKind::Fill { source, projection: Projection::default(), sampling };
            let blend = if made.mask.is_some() { tc::BlendMode::Multiply } else { tc::BlendMode::Normal };
            let effect = tc::Effect { blend, ..tc::Effect::new(project.alloc_id(), kind) };
            made.mask.get_or_insert_with(|| tc::Mask::new(tc::MaskBackground::Black)).effects.push(effect);
        }
        project.insert_layer(0, made, None, false).map_err(|e| e.to_string())?;
    }

    let baked = bake_maps(mesh, size, &wanted)?;
    let mut out = Composite::new(&CHANNELS, size);
    let inputs = Inputs {
        project: &project,
        ts: 0,
        mesh,
        gbuf: &gbuf,
        pixels: &Default::default(),
        baked: &baked,
        block_scales: project.texture_sets[0].block_scales(),
        preview: None,
        images: &images,
        bounds,
    };
    composite_tiles(&inputs, &mut out, &all_tiles(size, size));

    // Empty texels take the nearest colour, so that none of them shows in small mip levels.
    let spread = DilationMap::new(&gbuf.coverage_mask(), size, size, None);
    let png = |texel: &dyn Fn(u32, u32) -> [f32; 3]| -> Result<Arc<[u8]>, String> {
        let mut rgb: Vec<u8> = Vec::with_capacity((size * size * 3) as usize);
        for i in 0..size * size {
            rgb.extend(texel(i % size, i / size).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
        spread.apply(&mut rgb, 3);
        crate::layers::rgb_png(&rgb, size)
    };
    let read = |c: Channel, x: u32, y: u32| out.value(c, x, y);
    let shade = |x: u32, y: u32| baked.scalar(BakedMap::AmbientOcclusion, x, y, (size, size)).unwrap_or(1.0);
    let made = Images {
        base_color: png(&|x, y| read(Channel::BaseColor, x, y).map(crate::export::linear_to_srgb))?,
        orm: png(&|x, y| {
            let ao = read(Channel::AmbientOcclusion, x, y)[0] * shade(x, y);
            [ao, read(Channel::Roughness, x, y)[0], read(Channel::Metallic, x, y)[0]]
        })?,
        normal: has_normal.then(|| png(&|x, y| read(Channel::Normal, x, y))).transpose()?,
    };
    Ok((made, notes))
}

/// The layer's values, and its images projected from three sides.
fn fill(n: usize, layer: &Layer, radius: f32, images: &mut ImageStore) -> Result<tc::Fill, String> {
    let color = layer.color.map(srgb_to_linear);
    let mut sources = BTreeMap::from([
        (Channel::BaseColor, Source::Uniform(color)),
        (Channel::Metallic, Source::Uniform([layer.metallic; 3])),
        (Channel::Roughness, Source::Uniform([layer.roughness; 3])),
        (Channel::AmbientOcclusion, Source::Uniform([1.0; 3])),
        (Channel::Normal, Source::Uniform([0.5, 0.5, 1.0])),
    ]);
    let (mut projection, mut sampling) = (Projection::triplanar(), tc::Sampling::default());
    if let Some(maps) = &layer.maps {
        let mut add = |channel: Channel, data: &Arc<[u8]>, texel: &dyn Fn([f32; 3]) -> [f32; 3]| -> Result<(), String> {
            let image = image::load_from_memory(data).map_err(|e| format!("layer '{}': {e}", layer.name))?.to_rgb8();
            let rgba = image.pixels().map(|p| {
                let [r, g, b] = texel(p.0.map(|v| f32::from(v) / 255.0));
                [r, g, b, 1.0]
            });
            let name = format!("{n}_{channel:?}");
            images.insert(name.clone(), Arc::new(ImageRes::new(image.width(), image.height(), rgba.collect(), false)));
            sources.insert(channel, Source::image(name));
            Ok(())
        };
        if let Some(data) = &maps.base_color {
            add(Channel::BaseColor, data, &|p| [0, 1, 2].map(|k| srgb_to_linear(p[k]) * color[k]))?;
        }
        if let Some(data) = &maps.normal {
            add(Channel::Normal, data, &|p| p)?;
        }
        if let Some(data) = &maps.orm {
            add(Channel::AmbientOcclusion, data, &|p| [p[0]; 3])?;
            add(Channel::Roughness, data, &|p| [p[1] * layer.roughness; 3])?;
            add(Channel::Metallic, data, &|p| [p[2] * layer.metallic; 3])?;
        }
        if let Projection::Triplanar { scale, uv, .. } = &mut projection {
            // The compositor measures in half diagonals of the model's bounds.
            *scale = radius / maps.tile[0] as f32;
            uv.tiling = [1.0, (maps.tile[0] / maps.tile[1]) as f32];
        }
        if maps.nearest {
            sampling.filtering = tc::Filtering::Nearest;
        }
    }
    Ok(tc::Fill { sources, projection, sampling, link: None, material: None })
}

fn mask(layer: &Layer, project: &mut tc::Project, wanted: &mut BTreeSet<BakedMap>) -> Result<Option<tc::Mask>, String> {
    let Some(what) = &layer.mask else { return Ok(None) };
    let mut effects = crate::layer_presets::mask(&what.name).ok_or_else(|| format!("unknown mask '{}'", what.name))?;
    for (kind, _) in &mut effects {
        match kind {
            EffectKind::Generator(g) => {
                g.level = (g.level * what.amount).clamp(0.0, 1.0);
                g.noise_scale *= what.scale;
                g.seed = g.seed.wrapping_add(what.seed);
                wanted.extend(g.baked_maps_read());
            }
            EffectKind::Fill { source: Source::Procedural { pattern, .. }, .. } => {
                pattern.scale *= what.scale;
                pattern.seed = pattern.seed.wrapping_add(what.seed);
            }
            _ => {}
        }
    }
    if what.invert {
        effects.push((EffectKind::Filter(tc::Filter::Invert), tc::BlendMode::Normal));
    }
    let mut mask = tc::Mask::new(tc::MaskBackground::Black);
    for (kind, blend) in effects {
        mask.effects.push(tc::Effect { blend, ..tc::Effect::new(project.alloc_id(), kind) });
    }
    Ok(Some(mask))
}

/// The compositor takes a map it lacks for a flat surface, so one that was not made is an error.
fn bake_maps(mesh: &Mesh, size: u32, wanted: &BTreeSet<BakedMap>) -> Result<BakedMaps, String> {
    let mut settings = tc::BakeSettings::default();
    settings.common.resolution = tc::BakeResolution::from_pixels(size).ok_or_else(|| format!("no {size} px atlas"))?;
    settings.maps.select(wanted.iter().copied());
    let request = BakeRequest {
        mesh,
        bvh: &Bvh::new(mesh),
        material: 0,
        low_base_color: &[None],
        settings: &settings,
        high: None,
        cage: None,
        skew: None,
        cage_paint: None,
        tiles: (1, 1),
    };
    let out = bake(&request, &Progress::new()).map_err(|e| e.to_string())?;
    if let Some(missing) = wanted.iter().find(|m| !out.maps.contains_key(m)) {
        return Err(format!("the {} map could not be baked", missing.id()));
    }
    Ok(BakedMaps { resolution: out.resolution, maps: out.maps.into_iter().map(|(m, texels)| (m, Arc::new(texels))).collect() })
}
