//! The joints of an existing model, read from a `.gltf` or `.glb` file.

use crate::glb::{index, split};
use crate::math::{apply, mul, Mat4, Trs, IDENTITY};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Up axis of the joints in a skeleton file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axes {
    /// The game's own axes, as below the helper nodes of an exported unit.
    ZUp,
    /// glTF's axes, as in a finished model.
    YUp,
}

/// One joint; its transform is on glTF axes.
#[derive(Debug, Clone)]
pub struct Joint {
    pub name: String,
    /// Index of the parent, always lower than the joint's own.
    pub parent: Option<usize>,
    pub local: Trs,
    pub world: Mat4,
}

#[derive(Debug, Clone)]
pub struct Skeleton {
    pub(crate) joints: Vec<Joint>,
}

impl Skeleton {
    /// Read the joints from `root` down. Without `root`, a text file starts at the node named
    /// `root` if it has one (above it, game exports have helper nodes that turn the axes), and a
    /// `.glb` keeps all its nodes. Without `axes`, a text file is Z-up and a `.glb` Y-up.
    /// Nodes that only carry a mesh are left out.
    pub fn read(bytes: &[u8], root: Option<&str>, axes: Option<Axes>) -> Result<Self, String> {
        let binary = bytes.starts_with(b"glTF");
        let json: Value = if binary {
            split(bytes)?.0
        } else {
            serde_json::from_slice(bytes).map_err(|e| format!("skeleton file: {e}"))?
        };
        let nodes = json["nodes"].as_array().ok_or("the skeleton file has no nodes")?;
        let children: Vec<Vec<usize>> = nodes
            .iter()
            .map(|n| n["children"].as_array().into_iter().flatten().filter_map(index).collect())
            .collect();
        let named = |name: &str| -> Vec<usize> { (0..nodes.len()).filter(|&i| nodes[i]["name"] == name).collect() };
        let starts = match root {
            Some(name) => match named(name)[..] {
                [one] => vec![one],
                ref all => return Err(format!("the skeleton file has {} nodes named '{name}', not one", all.len())),
            },
            None => {
                let roots = if binary { Vec::new() } else { named("root") };
                if roots.is_empty() {
                    let below: BTreeSet<usize> = children.iter().flatten().copied().collect();
                    (0..nodes.len()).filter(|i| !below.contains(i)).collect()
                } else {
                    roots
                }
            }
        };
        let axes = axes.unwrap_or(if binary { Axes::YUp } else { Axes::ZUp });

        let mut out = Self { joints: Vec::new() };
        let mut seen = BTreeSet::new();
        let mut open: Vec<(usize, Option<usize>)> = starts.into_iter().rev().map(|i| (i, None)).collect();
        while let Some((i, parent)) = open.pop() {
            let node = nodes.get(i).ok_or("the skeleton file names a child that it lacks")?;
            if !seen.insert(i) {
                return Err("the skeleton file has a loop, or a joint with two parents".into());
            }
            if !node["mesh"].is_null() && children[i].is_empty() {
                continue;
            }
            let name = node["name"].as_str().ok_or_else(|| format!("joint {i} of the skeleton file has no name"))?;
            let local = local(node, axes).map_err(|e| format!("joint '{name}' of the skeleton file: {e}"))?;
            let at = out.push(name, parent, local);
            open.extend(children[i].iter().rev().map(|&c| (c, Some(at))));
        }
        if out.joints.is_empty() {
            return Err("the skeleton file has no joints, only nodes with a mesh".into());
        }
        check_names(out.joints.iter().map(|j| j.name.as_str()))?;
        Ok(out)
    }

    pub(crate) fn push(&mut self, name: &str, parent: Option<usize>, local: Trs) -> usize {
        let world = mul(&parent.map_or(IDENTITY, |p| self.joints[p].world), &local.matrix());
        self.joints.push(Joint { name: name.into(), parent, local, world });
        self.joints.len() - 1
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.joints.iter().position(|j| j.name == name)
    }

    /// `bone(...)` lines for a script in metres, one per joint, each at its joint.
    pub fn bone_lines(&self) -> String {
        let mut out = String::from("units(\"m\")\n");
        for j in &self.joints {
            let zup = |p: [f64; 3]| {
                // Short numbers: a micrometre is far below what the report calls moved.
                let [x, y, z] = [p[0], -p[2], p[1]].map(|v| (v * 1e6).round() / 1e6 + 0.0);
                format!("({x}, {y}, {z})")
            };
            let head = apply(&j.world, [0.0; 3]);
            let tail = [head[0], head[1] + 0.02, head[2]];
            let parent = j.parent.map_or("", |p| self.joints[p].name.as_str());
            out.push_str(&format!("bone(\"{}\", \"{parent}\", {}, {})\n", j.name, zup(head), zup(tail)));
        }
        out
    }
}

/// Refuse names that are the same, also without a `.001` at the end: HellForge drops that suffix,
/// and a repeated name stops the whole mod from loading.
pub(crate) fn check_names<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for name in names {
        let short = match name.rsplit_once('.') {
            Some((start, end)) if end.len() == 3 && end.bytes().all(|b| b.is_ascii_digit()) => start,
            _ => name,
        };
        if let Some(other) = seen.insert(short, name) {
            return Err(format!("two nodes have the same name for the game: '{other}' and '{name}'"));
        }
    }
    Ok(())
}

fn local(node: &Value, axes: Axes) -> Result<Trs, String> {
    if !node["matrix"].is_null() {
        return Err("has a matrix; write translation, rotation and scale instead".into());
    }
    let mut out = Trs {
        t: numbers(&node["translation"], Trs::IDENTITY.t).ok_or("bad translation")?,
        r: numbers(&node["rotation"], Trs::IDENTITY.r).ok_or("bad rotation")?,
        s: numbers(&node["scale"], Trs::IDENTITY.s).ok_or("bad scale")?,
    };
    if out.r.iter().map(|v| v * v).sum::<f64>() < 1e-12 {
        return Err("bad rotation".into());
    }
    if out.s.contains(&0.0) {
        return Err("a scale of 0 flattens it, so no part can hang there".into());
    }
    if axes == Axes::ZUp {
        let ([x, y, z], [a, b, c, w], [sx, sy, sz]) = (out.t, out.r, out.s);
        out = Trs { t: [x, z, -y], r: [a, c, -b, w], s: [sx, sz, sy] };
    }
    // No "-0.0" in the file.
    out.t = out.t.map(|v| v + 0.0);
    out.r = out.r.map(|v| v + 0.0);
    Ok(out)
}

fn numbers<const N: usize>(v: &Value, missing: [f64; N]) -> Option<[f64; N]> {
    if v.is_null() {
        return Some(missing);
    }
    let all: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).filter(|n| n.is_finite()).collect();
    all.try_into().ok()
}
