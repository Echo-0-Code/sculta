//! Tiling PBR texture sets cooked from text recipes, without a window, a GPU or another program.
//!
//! A recipe is a material graph in the format of the vendored evaluator
//! (`vendor/craft-material-graph/docs/format.md`). Its outputs are recognised by name and packed
//! the way glTF and `sculta-gamedev --texture` expect them. The same recipe, size and seed give
//! the same bytes on every machine and thread count.

mod retro;
mod surfaces;

pub use surfaces::{Surface, SURFACES};

use craft_material_graph::context::{EvalContext, FileSource, Files};
use craft_material_graph::graph::{self, Graph, Node};
use craft_material_graph::png::{self, ColorType};
use craft_material_graph::tex::{self, Tex};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a graph output is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    BaseColor,
    Normal,
    Occlusion,
    Roughness,
    Metallic,
    Height,
}

impl Use {
    const fn name(self) -> &'static str {
        match self {
            Self::BaseColor => "basecolor",
            Self::Normal => "normal",
            Self::Occlusion => "ambient_occlusion",
            Self::Roughness => "roughness",
            Self::Metallic => "metallic",
            Self::Height => "height",
        }
    }

    fn of(output: &str) -> Option<Self> {
        let name: String = output
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Some(match name.as_str() {
            "basecolor" | "albedo" => Self::BaseColor,
            "normal" => Self::Normal,
            "ambientocclusion" | "occlusion" | "ao" => Self::Occlusion,
            "roughness" => Self::Roughness,
            "metallic" | "metalness" => Self::Metallic,
            "height" => Self::Height,
            _ => return None,
        })
    }
}

/// A parsed recipe, ready to cook.
#[derive(Debug, Clone)]
pub struct Recipe {
    graph: Graph,
    dir: PathBuf,
    access: Access,
}

/// Which files a recipe may open besides itself.
#[derive(Debug, Clone, Default)]
pub enum Access {
    #[default]
    Anywhere,
    /// Only images and fonts inside these folders, and no linked recipes. With no folder: nothing.
    Within(Vec<PathBuf>),
}

/// The PNG files of one cooked recipe. A map whose outputs the recipe lacks is `None`.
#[derive(Debug, Clone, Default)]
pub struct Maps {
    pub width: usize,
    pub height: usize,
    /// sRGB, 8 bits a channel; RGBA only where the recipe makes it transparent.
    pub base_color: Option<Vec<u8>>,
    /// Tangent space, 8 bits a channel, +Y up as glTF and Godot want it.
    pub normal: Option<Vec<u8>>,
    /// R = occlusion, G = roughness, B = metallic, 8 bits a channel.
    pub orm: Option<Vec<u8>>,
    /// One channel, 16 bits.
    pub height_map: Option<Vec<u8>>,
    /// What the recipe left open, or has and is not written.
    pub notes: Vec<String>,
}

/// Files a recipe names are found from the recipe's folder, not from wherever the cook was started.
struct RecipeFolder(PathBuf, Access);

impl RecipeFolder {
    fn path(&self, path: &str) -> Result<PathBuf, String> {
        let file = self.0.join(path.replace('\\', "/"));
        let Access::Within(roots) = &self.1 else {
            return Ok(file);
        };
        let real = file.canonicalize().map_err(|e| e.to_string())?;
        let inside = |root: &PathBuf| root.canonicalize().is_ok_and(|root| real.starts_with(root));
        if roots.iter().any(inside) {
            Ok(real)
        } else {
            Err(format!("'{path}' is outside the allowed folders"))
        }
    }
}

impl FileSource for RecipeFolder {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(self.path(path)?).map_err(|e| e.to_string())
    }

    fn stamp(&self, path: &str) -> Option<(u64, u64)> {
        Files::disk().stamp(self.path(path).ok()?.to_str()?)
    }
}

impl Recipe {
    /// Reads a recipe file. Files and links in it are relative to its folder.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text =
            std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text, path.parent().unwrap_or(Path::new("")))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Whether the recipe's text alone decides the result: it opens no other file.
    pub fn is_self_contained(&self) -> bool {
        fn plain(g: &Graph) -> bool {
            g.links.is_empty()
                && g.nodes.values().all(|n| !n.strs.contains_key("file") && !n.strs.contains_key("font"))
                && g.subgraphs.values().all(plain)
        }
        plain(&self.graph)
    }

    /// Parses recipe text whose files and links are relative to `dir`.
    pub fn parse(text: &str, dir: &Path) -> Result<Self, String> {
        Self::parse_with(text, dir, Access::Anywhere)
    }

    /// Like [`Self::parse`], for recipes that may not open every file.
    pub fn parse_with(text: &str, dir: &Path, access: Access) -> Result<Self, String> {
        fn links(g: &Graph) -> bool {
            !g.links.is_empty() || g.subgraphs.values().any(links)
        }
        let mut graph = Graph::parse_unchecked(text).map_err(|e| e.to_string())?;
        if matches!(access, Access::Within(_)) && links(&graph) {
            return Err("linked recipes are not available when file access is limited".to_string());
        }
        let broken = graph.resolve_links(dir);
        if !broken.is_empty() {
            return Err(broken.join("; "));
        }
        graph.validate().map_err(|e| e.to_string())?;
        Ok(Self {
            graph,
            dir: dir.to_path_buf(),
            access,
        })
    }

    /// Width of one repeat in metres, where the recipe states it (`meta tile "2"`).
    pub fn tile(&self) -> Option<f64> {
        self.graph.meta.get("tile")?.parse().ok().filter(|t| *t > 0.0)
    }

    /// Gives the recipe's main colour (display values, 0 to 1), if it exposes `red`, `green` and
    /// `blue`. Returns whether it does.
    pub fn set_color(&mut self, rgb: [f32; 3]) -> bool {
        let names = ["red", "green", "blue"];
        let exposed = |name: &&str| self.graph.exposed.iter().any(|e| e.label == *name);
        names.iter().all(exposed) && names.iter().zip(rgb).all(|(name, v)| self.set(name, &[v]).is_ok())
    }

    /// Sets a parameter the recipe exposes.
    pub fn set(&mut self, name: &str, values: &[f32]) -> Result<(), String> {
        self.graph.set_param(name, values)
    }

    /// Shifts every random seed of the recipe: another surface of the same kind.
    pub const fn reseed(&mut self, seed: u32) {
        self.graph.seed_offset = self.graph.seed_offset.wrapping_add(seed);
    }

    /// Settings that no node of their kind documents. The evaluator ignores them, so a misspelt
    /// one would otherwise go unnoticed.
    pub fn unknown_settings(&self) -> Vec<String> {
        let mut found = Vec::new();
        check_settings(&self.graph, "", &mut found);
        found
    }

    /// Evaluates the recipe `size` pixels wide (its own `size` line, or 512, when `None`).
    pub fn cook(&self, size: Option<usize>) -> Result<Maps, String> {
        self.cook_with(size, None)
    }

    /// Only a base colour, averaged down to `width` pixels and 16 colours. Show it unfiltered.
    pub fn cook_retro(&self, width: usize) -> Result<Maps, String> {
        self.cook_with(None, Some(width.max(1)))
    }

    fn cook_with(&self, size: Option<usize>, retro: Option<usize>) -> Result<Maps, String> {
        let mut graph = self.graph.clone();
        let mut maps = Maps::default();
        let mut wanted: Vec<(Use, String)> = Vec::new();
        for (usage, ident, _) in graph.output_nodes() {
            match Use::of(&usage) {
                Some(u) if wanted.iter().any(|(w, _)| *w == u) => {
                    return Err(format!("more than one {} output", u.name()));
                }
                Some(u) => wanted.push((u, ident)),
                None => maps.notes.push(format!("output '{ident}' is not written")),
            }
        }
        if retro.is_some() {
            wanted.retain(|(u, _)| *u == Use::BaseColor);
        }
        if wanted.is_empty() {
            return Err(
                "no output to write: name one basecolor, normal, ambient_occlusion, roughness, metallic or height"
                    .to_string(),
            );
        }
        graph.keep_outputs(&wanted.iter().map(|(_, id)| id.as_str()).collect::<Vec<_>>())?;

        let context = EvalContext {
            files: Files(Arc::new(RecipeFolder(self.dir.clone(), self.access.clone()))),
            ..EvalContext::default()
        };
        let images = graph
            .evaluate_in(&context, size, &[])
            .map_err(|e| e.to_string())?;
        let get = |u: Use| {
            let (_, ident) = wanted.iter().find(|(w, _)| *w == u)?;
            images.get(ident)
        };
        maps.width = size.unwrap_or(graph.size);
        maps.height = graph.height_for(maps.width);
        let (w, h) = (maps.width, maps.height);
        if let Some((width, t)) = retro.zip(get(Use::BaseColor)) {
            let width = width.min(w);
            let height = (h * width / w).max(1);
            (maps.width, maps.height) = (width, height);
            maps.base_color = Some(png::encode(width, height, &retro::shrink(&t.px, (w, h), (width, height)), 8));
            return Ok(maps);
        }

        maps.base_color = get(Use::BaseColor).map(|t| png::encode(w, h, &t.px, 8));
        maps.normal = get(Use::Normal).map(|t| {
            let px: Vec<[f32; 4]> = t.px.iter().map(|p| [p[0], p[1], p[2], 1.0]).collect();
            png::encode(w, h, &px, 8)
        });
        let channels = [Use::Occlusion, Use::Roughness, Use::Metallic].map(|u| (u, get(u)));
        if channels.iter().any(|(_, t)| t.is_some()) {
            // A plain rough, unshadowed, non-metal surface.
            let missing = |u: Use| if u == Use::Metallic { 0.0 } else { 1.0 };
            for (u, _) in channels.iter().filter(|(_, t)| t.is_none()) {
                let note = format!("no {} output: orm.png has {} there", u.name(), missing(*u));
                maps.notes.push(note);
            }
            let px: Vec<[f32; 4]> = (0..w * h)
                .map(|i| {
                    let [o, r, m] =
                        channels.map(|(u, t)| t.map_or_else(|| missing(u), |t| grey(t, i)));
                    [o, r, m, 1.0]
                })
                .collect();
            maps.orm = Some(png::encode(w, h, &px, 8));
        }
        maps.height_map = get(Use::Height).map(|t| {
            let samples: Vec<u8> = (0..w * h)
                .flat_map(|i| ((grey(t, i).clamp(0.0, 1.0) * 65535.0 + 0.5) as u16).to_be_bytes())
                .collect();
            png::encode_raw(w, h, ColorType::Gray, 16, &samples, Default::default())
        });
        Ok(maps)
    }
}

impl Maps {
    /// The maps there are, with the file name ending of each.
    pub fn files(&self) -> impl Iterator<Item = (&'static str, &[u8])> {
        [
            ("basecolor", &self.base_color),
            ("normal", &self.normal),
            ("orm", &self.orm),
            ("height", &self.height_map),
        ]
        .into_iter()
        .filter_map(|(name, png)| Some((name, png.as_deref()?)))
    }
}

/// The value of a grey map; a coloured image wired to one counts by its brightness.
fn grey(t: &Tex, i: usize) -> f32 {
    let p = t.px.get(i).copied().unwrap_or_default();
    if p[0] == p[1] && p[1] == p[2] {
        p[0]
    } else {
        tex::lum(p)
    }
}

fn check_settings(graph: &Graph, inside: &str, found: &mut Vec<String>) {
    for (id, node) in &graph.nodes {
        let Some(spec) = graph::spec(&node.kind) else {
            continue;
        };
        for key in settings(node) {
            if !is_documented(key, spec.doc) {
                found.push(format!(
                    "{inside}node {id}: '{}' has no setting '{key}' ({})",
                    node.kind, spec.doc
                ));
            }
        }
    }
    for (name, sub) in &graph.subgraphs {
        // Linked graphs are someone else's file.
        if !graph.managed.contains(name) {
            check_settings(sub, &format!("{inside}{name}: "), found);
        }
    }
}

fn settings(node: &Node) -> impl Iterator<Item = &str> {
    let mut keys: Vec<&str> = node.nums.keys().chain(node.strs.keys()).map(String::as_str).collect();
    keys.sort_unstable();
    keys.into_iter()
}

/// Whether `doc` mentions `key`, or a numbered sibling of it (`p0 r0 ... p15 r15`).
fn is_documented(key: &str, doc: &str) -> bool {
    let bare = |s: &str| s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    matches!(key, "format" | "ofmt")
        || doc
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|w| w == key || (bare(w) < w.len() && bare(key) < key.len() && w[..bare(w)] == key[..bare(key)]))
}

/// Node kinds with their inputs and settings, one per line, whose text contains `filter`.
pub fn node_help(filter: &str) -> String {
    let mut out = String::new();
    for s in graph::SPECS.iter().filter(|s| s.kind.contains(filter) || s.doc.contains(filter)) {
        let inputs: Vec<String> = s
            .req
            .iter()
            .map(|r| (*r).to_string())
            .chain(s.opt.iter().map(|o| format!("[{o}]")))
            .collect();
        out.push_str(&format!("{}({}): {}\n", s.kind, inputs.join(" "), s.doc));
    }
    out
}
