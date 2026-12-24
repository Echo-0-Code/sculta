//! Bone names for the engine or tool a rigged export goes to.
//!
//! The common humanoid names of a script (`LeftForeArm`, `lowerarm_l`, `forearm.L`,
//! `mixamorig:LeftForeArm`, `ElbowL`) are recognised as one bone and written the way the target
//! spells it. Bones that are not recognised, or that the target has no name for, keep their name.
//! Only names change: rest pose, axes and roll stay as they are.

use crate::rig::{Bind, Rig};
use crate::scene::Scene;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

/// The naming schemes built in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    /// Names as the script has them.
    #[default]
    Keep,
    /// `SkeletonProfileHumanoid`.
    Godot,
    /// `HumanBodyBones`.
    Unity,
    /// Manny and Quinn.
    Unreal,
    /// Lower case with `.L` and `.R`, which Blender mirrors.
    Blender,
    /// `mixamorig:` names.
    Mixamo,
}

/// How a rigged export names its bones: a built-in scheme and, from a JSON file, names of your own.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoneNames {
    /// The scheme for every bone `names` leaves out.
    #[serde(default)]
    pub base: Scheme,
    /// New name per bone: the key is a bone of the script or a Godot humanoid name.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
}

/// What [`BoneNames::plan`] decided.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Renaming {
    /// Old name to new name, for the bones whose name changes.
    pub names: BTreeMap<String, String>,
    /// Bones that are no known humanoid bone.
    pub unknown: Vec<String>,
    /// Humanoid bones the scheme has no name for.
    pub unnamed: Vec<String>,
}

impl BoneNames {
    /// `keep`, `godot`, `unity`, `unreal`, `blender` or `mixamo`.
    pub fn scheme(name: &str) -> Option<Self> {
        let base = match name.to_ascii_lowercase().as_str() {
            "keep" => Scheme::Keep,
            "godot" => Scheme::Godot,
            "unity" => Scheme::Unity,
            "unreal" => Scheme::Unreal,
            "blender" => Scheme::Blender,
            "mixamo" => Scheme::Mixamo,
            _ => return None,
        };
        Some(Self { base, names: BTreeMap::new() })
    }

    /// `{"base": "mixamo", "names": {"LeftHand": "hand_left", "Tail1": "tail_a"}}`
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("bone names JSON: {e}"))
    }

    /// The new name of every bone of `rig`. Two bones with one name are an error naming both.
    pub fn plan(&self, rig: &Rig) -> Result<Renaming, String> {
        let slots = recognise(rig);
        let mut out = Renaming::default();
        let mut unused: Vec<&str> = self.names.keys().map(String::as_str).collect();
        let mut taken: HashMap<String, &str> = HashMap::new();
        for bone in &rig.bones {
            let slot = slots.get(bone.name.as_str());
            let humanoid = slot.and_then(|s| s.name(Scheme::Godot));
            let own = [Some(bone.name.as_str()), humanoid.as_deref()]
                .into_iter()
                .flatten()
                .find_map(|key| self.names.get_key_value(key));
            let new = if let Some((key, name)) = own {
                unused.retain(|k| k != key);
                if name.trim().is_empty() {
                    return Err(format!("bone names: '{key}' has an empty name"));
                }
                name.clone()
            } else {
                if self.base != Scheme::Keep {
                    match slot {
                        None => out.unknown.push(bone.name.clone()),
                        Some(s) if s.name(self.base).is_none() => out.unnamed.push(bone.name.clone()),
                        Some(_) => {}
                    }
                }
                slot.and_then(|s| s.name(self.base)).unwrap_or_else(|| bone.name.clone())
            };
            if let Some(other) = taken.insert(new.clone(), &bone.name) {
                return Err(format!("bone names: '{other}' and '{}' would both be called '{new}'", bone.name));
            }
            if new != bone.name {
                out.names.insert(bone.name.clone(), new);
            }
        }
        if let Some(key) = unused.first() {
            return Err(format!("bone names: '{key}' is neither a bone of this rig nor a humanoid bone it has"));
        }
        Ok(out)
    }
}

impl Renaming {
    fn of(&self, name: &str) -> String {
        self.names.get(name).cloned().unwrap_or_else(|| name.to_string())
    }

    fn keys<V: Clone>(&self, map: &BTreeMap<String, V>) -> BTreeMap<String, V> {
        map.iter().map(|(bone, v)| (self.of(bone), v.clone())).collect()
    }

    /// `rig` with its bones renamed everywhere: skeleton, binds, poses, clips, springs, weight
    /// brushes and limits.
    pub fn rig(&self, rig: &Rig) -> Rig {
        let mut out = rig.clone();
        for bone in &mut out.bones {
            bone.name = self.of(&bone.name);
            bone.parent = self.of(&bone.parent);
        }
        for bind in out.bind.values_mut() {
            match bind {
                Bind::One(bone) => *bone = self.of(bone),
                Bind::Many(bones) => bones.iter_mut().for_each(|b| *b = self.of(b)),
            }
        }
        for pose in out.poses.values_mut() {
            *pose = self.keys(pose);
        }
        for clip in out.anims.values_mut() {
            clip.tracks = self.keys(&clip.tracks);
            clip.loaded = self.keys(&clip.loaded);
        }
        for brush in &mut out.weights {
            brush.bone = self.of(&brush.bone);
        }
        out.limits = self.keys(&out.limits);
        for skin in out.loaded_skins.values_mut() {
            std::sync::Arc::make_mut(skin).bones.iter_mut().for_each(|b| *b = self.of(b));
        }
        for spring in &mut out.springs {
            for key in ["root", "end"] {
                if let Some(bone) = spring.get(key).and_then(|v| v.as_str()).map(|b| self.of(b)) {
                    spring[key] = bone.into();
                }
            }
        }
        out
    }

    /// `scene` with the bones of its markers renamed.
    pub fn scene(&self, scene: &Scene) -> Scene {
        let mut out = scene.clone();
        out.rename_marker_bones(|bone| self.of(bone));
        out
    }

    /// Lines for the user: how many bones changed and which kept their name.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = vec![format!("bone names: {} renamed", self.names.len())];
        for (why, bones) in [("not recognised", &self.unknown), ("no name in this scheme", &self.unnamed)] {
            if !bones.is_empty() {
                notes.push(format!("bones that keep their name ({why}): {}", bones.join(", ")));
            }
        }
        notes
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    Hips,
    /// Which humanoid spine bone, if any, and the place in the chain from the hips.
    Torso(Option<Torso>, usize),
    Neck(usize),
    Head,
    HeadEnd,
    Jaw,
    Eye,
    Limb(Limb),
    Twist(Limb, usize),
    /// Thumb to little finger (0 to 4), and the joint from the palm, 1 to 4.
    Finger(usize, usize),
    ToeEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Torso {
    Spine,
    Chest,
    UpperChest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Limb {
    Shoulder,
    UpperArm,
    LowerArm,
    Hand,
    UpperLeg,
    LowerLeg,
    Foot,
    Toes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Slot {
    side: Option<Side>,
    part: Part,
}

/// Godot and Unity share these; then Unreal, Blender and Mixamo.
fn limb_names(limb: Limb) -> [&'static str; 4] {
    match limb {
        Limb::Shoulder => ["Shoulder", "clavicle", "shoulder", "Shoulder"],
        Limb::UpperArm => ["UpperArm", "upperarm", "upper_arm", "Arm"],
        Limb::LowerArm => ["LowerArm", "lowerarm", "forearm", "ForeArm"],
        Limb::Hand => ["Hand", "hand", "hand", "Hand"],
        Limb::UpperLeg => ["UpperLeg", "thigh", "thigh", "UpLeg"],
        Limb::LowerLeg => ["LowerLeg", "calf", "shin", "Leg"],
        Limb::Foot => ["Foot", "foot", "foot", "Foot"],
        Limb::Toes => ["Toes", "ball", "toe", "ToeBase"],
    }
}

impl Slot {
    fn name(&self, scheme: Scheme) -> Option<String> {
        use Scheme::{Blender, Godot, Keep, Mixamo, Unity, Unreal};
        let column = match scheme {
            Keep => return None,
            Godot | Unity => 0,
            Unreal => 1,
            Blender => 2,
            Mixamo => 3,
        };
        // The bone's own name in the scheme, before the side is added.
        let body = match self.part {
            Part::Hips => ["Hips", "pelvis", "hips", "Hips"][column].to_string(),
            Part::Head => ["Head", "head", "head", "Head"][column].to_string(),
            Part::Torso(torso, place) => match scheme {
                Unreal => format!("spine_{:02}", place + 1),
                Mixamo if place == 0 => "Spine".into(),
                Mixamo => format!("Spine{place}"),
                _ => {
                    let blender = scheme == Blender;
                    match torso? {
                        Torso::Spine if blender => "spine",
                        Torso::Spine => "Spine",
                        Torso::Chest if blender => "chest",
                        Torso::Chest => "Chest",
                        Torso::UpperChest if blender => "upper_chest",
                        Torso::UpperChest => "UpperChest",
                    }
                    .into()
                }
            },
            Part::Neck(place) => match (scheme, place) {
                (Unreal, _) => format!("neck_{:02}", place + 1),
                (Blender, 0) => "neck".into(),
                (_, 0) => "Neck".into(),
                (Mixamo, _) => format!("Neck{place}"),
                _ => return None,
            },
            Part::HeadEnd if scheme == Mixamo => "HeadTop_End".into(),
            Part::ToeEnd if scheme == Mixamo => "Toe_End".into(),
            Part::HeadEnd | Part::ToeEnd => return None,
            // Neither Manny nor a Mixamo skeleton has a jaw or eyes.
            Part::Jaw => match scheme {
                Unreal | Mixamo => return None,
                Blender => "jaw".into(),
                _ => "Jaw".into(),
            },
            Part::Eye => match scheme {
                Unreal | Mixamo => return None,
                Blender => "eye".into(),
                _ => "Eye".into(),
            },
            Part::Limb(limb) => limb_names(limb)[column].into(),
            Part::Twist(limb, n) => {
                let limb = limb_names(limb)[column];
                match (scheme, n) {
                    (Unreal, _) => format!("{limb}_twist_{n:02}"),
                    (Blender, _) => format!("{limb}_twist.{n:02}"),
                    (_, 1) => format!("{limb}Twist"),
                    _ => format!("{limb}Twist{n}"),
                }
            }
            Part::Finger(finger, joint) => {
                let title = ["Thumb", "Index", "Middle", "Ring", "Little"][finger];
                let lower = ["thumb", "index", "middle", "ring", "pinky"][finger];
                match scheme {
                    Mixamo => format!("Hand{}{joint}", if finger == 4 { "Pinky" } else { title }),
                    _ if joint > 3 => return None,
                    Unreal => format!("{lower}_{joint:02}"),
                    Blender if finger == 0 => format!("thumb.{joint:02}"),
                    Blender => format!("f_{lower}.{joint:02}"),
                    Godot if finger == 0 => format!("Thumb{}", ["Metacarpal", "Proximal", "Distal"][joint - 1]),
                    _ => format!("{title}{}", ["Proximal", "Intermediate", "Distal"][joint - 1]),
                }
            }
        };
        let (word, letter) = match self.side {
            None => ("", ""),
            Some(Side::Left) => ("Left", "l"),
            Some(Side::Right) => ("Right", "r"),
        };
        Some(match scheme {
            Mixamo => format!("mixamorig:{word}{body}"),
            _ if self.side.is_none() => body,
            Unreal => format!("{body}_{letter}"),
            Blender => format!("{body}.{}", letter.to_uppercase()),
            _ => format!("{word}{body}"),
        })
    }
}

/// Lower-case words and numbers of a bone name, without a namespace such as `mixamorig:`.
fn words(name: &str) -> Vec<String> {
    let mut name = name.rsplit(':').next().unwrap_or(name);
    for prefix in ["mixamorig_", "mixamorig", "DEF-", "ORG-", "Bip001 ", "Bip01 "] {
        name = name.strip_prefix(prefix).unwrap_or(name);
    }
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<char> = None;
    for c in name.chars() {
        if c.is_alphanumeric() {
            let joins = last.is_some_and(|l| {
                l.is_alphanumeric() && l.is_ascii_digit() == c.is_ascii_digit() && !(l.is_lowercase() && c.is_uppercase())
            });
            match out.last_mut() {
                Some(word) if joins => word.extend(c.to_lowercase()),
                _ => out.push(c.to_lowercase().collect()),
            }
        }
        last = Some(c);
    }
    out
}

/// A bone name read on its own, before the rest of the skeleton settles what is ambiguous.
#[derive(Clone)]
struct Read {
    side: Option<Side>,
    /// Words other than side, numbers and `twist`, run together.
    word: String,
    number: Option<usize>,
    twist: bool,
}

fn read(name: &str) -> Option<Read> {
    let mut out = Read { side: None, word: String::new(), number: None, twist: false };
    for word in words(name) {
        let side = match word.as_str() {
            "left" | "l" => Some(Side::Left),
            "right" | "r" => Some(Side::Right),
            _ => None,
        };
        if side.is_some() {
            if out.side.is_some() {
                return None;
            }
            out.side = side;
        } else if word == "twist" {
            out.twist = true;
        } else if let Ok(n) = word.parse() {
            if out.number.replace(n).is_some() {
                return None;
            }
        } else {
            out.word += &word;
        }
    }
    Some(out)
}

fn limb(word: &str) -> Option<Limb> {
    Some(match word {
        "shoulder" | "clavicle" | "collar" | "collarbone" => Limb::Shoulder,
        "upperarm" | "uparm" | "arm" => Limb::UpperArm,
        "lowerarm" | "forearm" | "elbow" => Limb::LowerArm,
        "hand" | "wrist" => Limb::Hand,
        "upperleg" | "upleg" | "thigh" | "hip" => Limb::UpperLeg,
        "lowerleg" | "leg" | "calf" | "shin" | "knee" => Limb::LowerLeg,
        "foot" | "ankle" => Limb::Foot,
        "toe" | "toes" | "toebase" | "ball" => Limb::Toes,
        _ => return None,
    })
}

fn finger(word: &str) -> Option<(usize, &str)> {
    let word = word.strip_prefix("hand").unwrap_or(word);
    let word = word.strip_prefix("finger").or_else(|| word.strip_prefix('f')).unwrap_or(word);
    [("thumb", 0), ("index", 1), ("middle", 2), ("mid", 2), ("ring", 3), ("little", 4), ("pinky", 4)]
        .into_iter()
        .find_map(|(name, i)| Some((i, word.strip_prefix(name)?)))
        .map(|(i, rest)| (i, rest.strip_prefix("finger").unwrap_or(rest)))
}

/// The part a bone plays in a humanoid, whatever the naming. `bool` is true for the right side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Humanoid {
    Hips,
    /// 0 for the spine, 1 for the chest, 2 for the upper chest.
    Torso(u8),
    Neck,
    Head,
    Shoulder(bool),
    UpperArm(bool),
    LowerArm(bool),
    Hand(bool),
    UpperLeg(bool),
    LowerLeg(bool),
    Foot(bool),
    Toes(bool),
    /// Thumb to little finger, 0 to 4, and the joint.
    Finger(bool, usize, usize),
}

/// The bones of `rig` that a humanoid has, by index. Each part is held by one bone.
pub(crate) fn humanoid(rig: &Rig) -> std::collections::BTreeMap<usize, Humanoid> {
    let slots = recognise(rig);
    let mut out = std::collections::BTreeMap::new();
    for (i, bone) in rig.bones.iter().enumerate() {
        let Some(slot) = slots.get(bone.name.as_str()) else { continue };
        let right = slot.side == Some(Side::Right);
        let role = match slot.part {
            Part::Hips => Humanoid::Hips,
            Part::Torso(Some(Torso::Spine), _) => Humanoid::Torso(0),
            Part::Torso(Some(Torso::Chest), _) => Humanoid::Torso(1),
            Part::Torso(Some(Torso::UpperChest), _) => Humanoid::Torso(2),
            Part::Neck(n) if n <= 1 => Humanoid::Neck,
            Part::Head => Humanoid::Head,
            Part::Limb(Limb::Shoulder) => Humanoid::Shoulder(right),
            Part::Limb(Limb::UpperArm) => Humanoid::UpperArm(right),
            Part::Limb(Limb::LowerArm) => Humanoid::LowerArm(right),
            Part::Limb(Limb::Hand) => Humanoid::Hand(right),
            Part::Limb(Limb::UpperLeg) => Humanoid::UpperLeg(right),
            Part::Limb(Limb::LowerLeg) => Humanoid::LowerLeg(right),
            Part::Limb(Limb::Foot) => Humanoid::Foot(right),
            Part::Limb(Limb::Toes) => Humanoid::Toes(right),
            Part::Finger(finger, joint) => Humanoid::Finger(right, finger, joint),
            _ => continue,
        };
        if !out.values().any(|r| *r == role) {
            out.insert(i, role);
        }
    }
    if out.values().any(|r| *r == Humanoid::Hips) {
        return out;
    }
    // Rigify calls its hips "spine": the hips are what both legs hang from.
    let above = |mut i: usize| {
        let mut all = Vec::new();
        while let Some(p) = rig.bones.iter().position(|b| b.name == rig.bones[i].parent) {
            all.push(p);
            i = p;
        }
        all
    };
    let leg = |right: bool| out.iter().find(|(_, r)| **r == Humanoid::UpperLeg(right)).map(|(i, _)| above(*i));
    let hips = leg(false).zip(leg(true)).and_then(|(l, r)| l.into_iter().find(|i| r.contains(i)));
    if let Some(hips) = hips {
        // The bones after it are the spine, the chest and the upper chest.
        out.retain(|_, r| !matches!(r, Humanoid::Torso(_)));
        out.insert(hips, Humanoid::Hips);
        let mut torso: Vec<usize> = (0..rig.bones.len())
            .filter(|&i| i != hips && matches!(slots.get(rig.bones[i].name.as_str()), Some(Slot { part: Part::Torso(..), .. })))
            .collect();
        torso.sort_by_key(|&i| above(i).len());
        for (n, i) in torso.into_iter().take(3).enumerate() {
            out.insert(i, Humanoid::Torso(n as u8));
        }
    }
    out
}

/// The humanoid bone each bone of `rig` is, by name and by what else the skeleton has.
fn recognise(rig: &Rig) -> HashMap<&str, Slot> {
    let bones: Vec<(&str, Read)> = rig.bones.iter().filter_map(|b| Some((b.name.as_str(), read(&b.name)?))).collect();
    let has = |side: Option<Side>, test: &dyn Fn(&str) -> bool| {
        bones.iter().any(|(_, r)| r.side == side && !r.twist && test(&r.word))
    };
    let depth = |name: &str| {
        let mut at = rig.bone(name);
        let mut n = 0;
        while let Some(parent) = at.and_then(|b| rig.bone(&b.parent)) {
            at = Some(parent);
            n += 1;
        }
        n
    };
    // "Shoulder" is the upper arm in a skeleton that goes on to an elbow, and a lone "leg" is the
    // upper leg.
    let settle = |side: Option<Side>, word: &str| -> Option<Limb> {
        let found = limb(word)?;
        let have = |l: Limb| has(side, &|w| w != word && limb(w) == Some(l));
        Some(match found {
            Limb::Shoulder if word == "shoulder" && !have(Limb::UpperArm) && have(Limb::LowerArm) => Limb::UpperArm,
            Limb::LowerLeg if word == "leg" && !have(Limb::UpperLeg) => Limb::UpperLeg,
            other => other,
        })
    };
    let mut out: HashMap<&str, Slot> = HashMap::new();
    let mut torso: Vec<(&str, Option<Torso>)> = Vec::new();
    let mut necks: Vec<&str> = Vec::new();
    for (name, r) in &bones {
        let part = match (r.side, r.word.as_str()) {
            (Some(_), word) if r.twist => {
                settle(r.side, word).filter(|_| (1..100).contains(&r.number.unwrap_or(1))).map(|l| Part::Twist(l, r.number.unwrap_or(1)))
            }
            _ if r.twist => None,
            (None, "hips" | "hip" | "pelvis") if r.number.is_none() => Some(Part::Hips),
            (None, "spine") => {
                torso.push((name, None));
                None
            }
            (None, "chest") if r.number.is_none() => {
                torso.push((name, Some(Torso::Chest)));
                None
            }
            (None, "upperchest") if r.number.is_none() => {
                torso.push((name, Some(Torso::UpperChest)));
                None
            }
            (None, "neck") => {
                necks.push(name);
                None
            }
            (None, "head") if r.number.is_none() => Some(Part::Head),
            (None, "headend" | "headtopend" | "headtop") if r.number.is_none() => Some(Part::HeadEnd),
            (None, "jaw") if r.number.is_none() => Some(Part::Jaw),
            (Some(_), "eye") if r.number.is_none() => Some(Part::Eye),
            (Some(_), "toeend") if r.number.is_none() => Some(Part::ToeEnd),
            (Some(_), word) => match (finger(word), r.number) {
                (Some((f, "")), n) => Some(n.unwrap_or(1)).filter(|n| (1..=4).contains(n)).map(|n| Part::Finger(f, n)),
                (Some((f, joint)), None) => match joint {
                    // Godot counts the thumb from its metacarpal, Unity from its proximal.
                    "metacarpal" if f == 0 => Some(1),
                    "proximal" if f == 0 && has(r.side, &|w| finger(w) == Some((0, "metacarpal"))) => Some(2),
                    "proximal" => Some(1),
                    "intermediate" => Some(2),
                    "distal" => Some(3),
                    _ => None,
                }
                .map(|n| Part::Finger(f, n)),
                (None, None) => settle(r.side, word).map(Part::Limb),
                _ => None,
            },
            _ => None,
        };
        if let Some(part) = part {
            out.insert(name, Slot { side: r.side, part });
        }
    }
    torso.sort_by_key(|(name, _)| depth(name));
    necks.sort_by_key(|name| depth(name));
    // Spine bones take the humanoid names not used outright, in order; the last of many takes the
    // last name.
    let free: Vec<Torso> = [Torso::Spine, Torso::Chest, Torso::UpperChest]
        .into_iter()
        .filter(|t| !torso.iter().any(|(_, named)| *named == Some(*t)))
        .collect();
    let spines = torso.iter().filter(|(_, named)| named.is_none()).count();
    let mut nth = 0;
    for (place, (name, named)) in torso.iter().enumerate() {
        let which = named.or_else(|| {
            nth += 1;
            if nth == spines && spines > free.len() {
                free.last().copied()
            } else if nth < free.len() || spines <= free.len() {
                free.get(nth - 1).copied()
            } else {
                None
            }
        });
        out.insert(name, Slot { side: None, part: Part::Torso(which, place) });
    }
    for (place, name) in necks.into_iter().enumerate() {
        out.insert(name, Slot { side: None, part: Part::Neck(place) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Bone;

    fn chain(names: &[&str]) -> Rig {
        let mut rig = Rig::default();
        for (i, name) in names.iter().enumerate() {
            rig.bones.push(Bone {
                name: (*name).into(),
                parent: if i == 0 { String::new() } else { names[i - 1].into() },
                head: [0.0, 0.0, i as f64],
                tail: [0.0, 0.0, i as f64 + 1.0],
                rest: None,
                orient: false,
            });
        }
        rig
    }

    fn renamed(scheme: &str, names: &[&str]) -> Vec<String> {
        let rig = chain(names);
        let plan = BoneNames::scheme(scheme).unwrap().plan(&rig).unwrap();
        plan.rig(&rig).bones.into_iter().map(|b| b.name).collect()
    }

    const GODOT: [&str; 20] = [
        "Hips", "Spine", "Chest", "UpperChest", "Neck", "Head", "LeftShoulder", "LeftUpperArm", "LeftLowerArm",
        "LeftHand", "LeftThumbMetacarpal", "LeftThumbProximal", "LeftThumbDistal", "LeftIndexProximal",
        "LeftIndexIntermediate", "LeftLittleDistal", "RightUpperLeg", "RightLowerLeg", "RightFoot", "RightToes",
    ];
    const UNITY: [&str; 20] = [
        "Hips", "Spine", "Chest", "UpperChest", "Neck", "Head", "LeftShoulder", "LeftUpperArm", "LeftLowerArm",
        "LeftHand", "LeftThumbProximal", "LeftThumbIntermediate", "LeftThumbDistal", "LeftIndexProximal",
        "LeftIndexIntermediate", "LeftLittleDistal", "RightUpperLeg", "RightLowerLeg", "RightFoot", "RightToes",
    ];
    const UNREAL: [&str; 20] = [
        "pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head", "clavicle_l", "upperarm_l", "lowerarm_l",
        "hand_l", "thumb_01_l", "thumb_02_l", "thumb_03_l", "index_01_l", "index_02_l", "pinky_03_l", "thigh_r",
        "calf_r", "foot_r", "ball_r",
    ];
    const BLENDER: [&str; 20] = [
        "hips", "spine", "chest", "upper_chest", "neck", "head", "shoulder.L", "upper_arm.L", "forearm.L", "hand.L",
        "thumb.01.L", "thumb.02.L", "thumb.03.L", "f_index.01.L", "f_index.02.L", "f_pinky.03.L", "thigh.R", "shin.R",
        "foot.R", "toe.R",
    ];
    const MIXAMO: [&str; 20] = [
        "mixamorig:Hips", "mixamorig:Spine", "mixamorig:Spine1", "mixamorig:Spine2", "mixamorig:Neck", "mixamorig:Head",
        "mixamorig:LeftShoulder", "mixamorig:LeftArm", "mixamorig:LeftForeArm", "mixamorig:LeftHand",
        "mixamorig:LeftHandThumb1", "mixamorig:LeftHandThumb2", "mixamorig:LeftHandThumb3", "mixamorig:LeftHandIndex1",
        "mixamorig:LeftHandIndex2", "mixamorig:LeftHandPinky3", "mixamorig:RightUpLeg", "mixamorig:RightLeg",
        "mixamorig:RightFoot", "mixamorig:RightToeBase",
    ];

    #[test]
    fn every_scheme_turns_into_every_other() {
        let all = [("godot", GODOT), ("unity", UNITY), ("unreal", UNREAL), ("blender", BLENDER), ("mixamo", MIXAMO)];
        for (from, source) in all {
            for (to, target) in all {
                assert_eq!(renamed(to, &source), target, "{from} to {to}");
            }
            assert_eq!(renamed("keep", &source), source);
        }
    }

    #[test]
    fn loose_names_and_twist_bones_are_recognised() {
        assert_eq!(
            renamed("mixamo", &["pelvis", "spine", "ShoulderL", "ElbowL", "WristL", "LegR", "KneeR", "Jaw", "EyeL", "BrowL"]),
            [
                "mixamorig:Hips", "mixamorig:Spine", "mixamorig:LeftArm", "mixamorig:LeftForeArm", "mixamorig:LeftHand",
                "mixamorig:RightUpLeg", "mixamorig:RightLeg", "Jaw", "EyeL", "BrowL"
            ]
        );
        assert_eq!(
            renamed("unreal", &["LeftArm", "LeftForeArm", "LeftForeArmTwist", "LeftForeArmTwist2", "ik_hand_l"]),
            ["upperarm_l", "lowerarm_l", "lowerarm_twist_01_l", "lowerarm_twist_02_l", "ik_hand_l"]
        );
        assert_eq!(renamed("blender", &["lowerarm_twist_01_r"]), ["forearm_twist.01.R"]);
        assert_eq!(
            renamed("godot", &["spine_01", "spine_02", "spine_03", "spine_04", "spine_05"]),
            ["Spine", "Chest", "spine_03", "spine_04", "UpperChest"]
        );
    }

    #[test]
    fn clashes_name_both_bones_and_custom_files_win() {
        let clash = BoneNames::scheme("godot").unwrap().plan(&chain(&["Hips", "pelvis"])).unwrap_err();
        assert!(clash.contains("'Hips' and 'pelvis'"), "{clash}");
        let kept = BoneNames::scheme("unreal").unwrap().plan(&chain(&["foot_l", "LeftFoot"])).unwrap_err();
        assert!(kept.contains("'foot_l' and 'LeftFoot'"), "{kept}");
        let own = BoneNames::from_json(r#"{"base": "mixamo", "names": {"LeftHand": "paw", "Tail": "tail_a"}}"#).unwrap();
        let rig = chain(&["Hips", "hand_l", "Tail"]);
        let names: Vec<String> = own.plan(&rig).unwrap().rig(&rig).bones.into_iter().map(|b| b.name).collect();
        assert_eq!(names, ["mixamorig:Hips", "paw", "tail_a"]);
        assert!(own.plan(&chain(&["Hips"])).unwrap_err().contains("LeftHand"));
        assert!(BoneNames::from_json(r#"{"base": "maya"}"#).is_err());
    }
}
