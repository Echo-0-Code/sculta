//! Moving a clip from one skeleton to another (`retarget`).
//!
//! Everything here is in glTF terms (Y up, metres). A mapped bone turns by as much as its source
//! does from rest; limbs are first laid along the source's limbs, so an A-pose can take a clip made
//! for a T-pose. The hips move by the source's hips scaled by leg length. With `feet`, each ankle
//! then follows the scaled path of the source's, so a foot that stands still stays where it is.

use crate::bone_names::Humanoid;
use crate::math::Vec3;
use crate::rig::{Clip, Rig};
use crate::rig_import::{apply, compose, decompose, inverse, mul, to_gltf, Armature, Channel, Mat4, IDENTITY};
use crate::scene::{Scene, SceneError};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const FPS: f64 = 30.0;
const MAX_FRAMES: usize = 40_000;

/// What `retarget` is told besides the clip and the file.
#[derive(Debug, Clone, Default)]
pub struct RetargetOptions {
    /// Name of the new clip; the source's name when `None`.
    pub name: Option<String>,
    /// Pairs of this rig's bone and the source's. They win over names that match by themselves.
    pub map: Vec<(String, String)>,
    /// Leave the feet where the turned legs put them.
    pub free_feet: bool,
    /// Pairs of a hand bone and the marker it holds on to.
    pub hands: Vec<(String, String)>,
}

/// What came out of a retarget.
#[derive(Debug, Clone, Default)]
pub struct Retargeted {
    pub clip: String,
    pub bones: usize,
    /// Source bones with keys that no bone here takes.
    pub unused: Vec<String>,
    /// Hip movement scale: leg length here over leg length there.
    pub scale: f64,
    /// Furthest a foot on the ground slides, in millimetres; `None` without legs.
    pub slide_mm: Option<f64>,
    /// Hands that could not reach their marker, with the largest gap in millimetres.
    pub short: Vec<(String, f64)>,
}

/// A marker's rest place in glTF terms and the bone it hangs from, by name.
pub type Markers<'a> = dyn Fn(&str) -> Option<([f64; 3], Option<String>)> + 'a;

fn vec(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(p)
}

fn place(m: &Mat4) -> Vec3 {
    Vec3::new(m[0][3], m[1][3], m[2][3])
}

/// The rotation in `m`, without move and scale.
fn turn(m: &Mat4) -> Mat4 {
    compose([0.0; 3], decompose(m).1, [1.0; 3])
}

fn spin(m: &Mat4, v: Vec3) -> Vec3 {
    vec(apply(m, v.to_array()))
}

/// `rotation` that takes `from` to `to`.
fn about(rotation: &Mat4, from: Vec3, to: Vec3) -> Mat4 {
    let shift = to - spin(rotation, from);
    let mut out = *rotation;
    for (r, v) in shift.to_array().into_iter().enumerate() {
        out[r][3] = v;
    }
    out
}

fn arc(from: Vec3, to: Vec3) -> Mat4 {
    let (a, b) = (from.normalized(), to.normalized());
    let (axis, dot) = (a.cross(b), a.dot(b));
    if axis.len() < 1e-12 && dot > 0.0 {
        return IDENTITY;
    }
    if dot < -1.0 + 1e-12 {
        let side = if a.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
        let n = a.cross(side).normalized();
        return compose([0.0; 3], [n.x, n.y, n.z, 0.0], [1.0; 3]);
    }
    compose([0.0; 3], [axis.x, axis.y, axis.z, 1.0 + dot], [1.0; 3])
}

fn yaw(from: Vec3, to: Vec3) -> Mat4 {
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
    if flat(from).len() < 1e-9 || flat(to).len() < 1e-9 {
        return IDENTITY;
    }
    let (a, b) = (flat(from).normalized(), flat(to).normalized());
    let angle = a.cross(b).y.atan2(a.dot(b));
    compose([0.0; 3], [0.0, (angle / 2.0).sin(), 0.0, (angle / 2.0).cos()], [1.0; 3])
}

/// A skeleton with what is asked of it over and over.
struct Skeleton<'a> {
    rig: &'a Rig,
    rest: Vec<Mat4>,
    parent: Vec<Option<usize>>,
    /// Parents before children.
    order: Vec<usize>,
}

impl<'a> Skeleton<'a> {
    fn new(rig: &'a Rig, k: f64) -> Result<Self, String> {
        let rest = rig.rest_worlds(k);
        if rest.iter().any(|m| inverse(m).is_none()) {
            return Err("a bone has no size".into());
        }
        let index: HashMap<&str, usize> = rig.bones.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();
        let parent: Vec<Option<usize>> = rig.bones.iter().map(|b| index.get(b.parent.as_str()).copied()).collect();
        let depth = |mut i: usize| {
            let mut n = 0;
            while let Some(p) = parent[i] {
                i = p;
                n += 1;
            }
            n
        };
        let mut order: Vec<usize> = (0..rest.len()).collect();
        order.sort_by_key(|&i| depth(i));
        Ok(Self { rig, rest, parent, order })
    }

    fn head(&self, i: usize) -> Vec3 {
        place(&self.rest[i])
    }

    /// How far each bone is moved from rest, in the scene's space.
    fn pose(&self, clip: &Clip, time: f64) -> Vec<Mat4> {
        let mut out = vec![IDENTITY; self.rest.len()];
        for &i in &self.order {
            let up = self.parent[i].map_or(IDENTITY, |p| out[p]);
            let own = clip.loaded.get(&self.rig.bones[i].name);
            let own = own.and_then(|channels| self.rig.loaded_motion(i, &self.rest, channels, time));
            out[i] = own.map_or(up, |d| mul(&up, &d));
        }
        out
    }

    fn below(&self, mut i: usize, top: usize) -> bool {
        while let Some(p) = self.parent[i] {
            if p == top {
                return true;
            }
            i = p;
        }
        false
    }
}

/// One leg or arm: upper bone, lower bone, end, and the toes of a leg.
#[derive(Clone, Copy)]
struct Limb {
    upper: usize,
    lower: usize,
    end: usize,
    tip: Option<usize>,
}

impl Limb {
    fn length(&self, s: &Skeleton<'_>) -> f64 {
        (s.head(self.lower) - s.head(self.upper)).len() + (s.head(self.end) - s.head(self.lower)).len()
    }
}

/// Turn the two bones of `limb` so its end is at `goal`, bending the way it bends already. Returns
/// how far short it falls.
fn reach(s: &Skeleton<'_>, limb: Limb, pose: &mut [Mat4], goal: Vec3, forward: Vec3) -> f64 {
    let at = |pose: &[Mat4], i: usize| spin(&pose[i], s.head(i));
    let (root, knee, end) = (at(pose, limb.upper), at(pose, limb.lower), at(pose, limb.end));
    let (la, lb) = ((knee - root).len(), (end - knee).len());
    let to = goal - root;
    if la < 1e-9 || lb < 1e-9 || to.len() < 1e-9 || (end - goal).len() < 1e-12 {
        return 0.0;
    }
    let along = to.normalized();
    let dist = to.len().clamp((la - lb).abs() + 1e-9, (la + lb) * (1.0 - 1e-6));
    let side = |v: Vec3| v - along * v.dot(along);
    // Bend towards where the joint is now; a straight limb bends forwards.
    let line = (end - root).normalized();
    let out = knee - root;
    let bent = out - line * out.dot(line);
    let pole = if bent.len() > la * 1e-3 { side(spin(&arc(line, along), bent)) } else { side(forward) };
    let pole = if pole.len() > 1e-9 { pole.normalized() } else { side(Vec3::new(0.3, 0.5, 0.8)).normalized() };
    let cos = ((la * la + dist * dist - lb * lb) / (2.0 * la * dist)).clamp(-1.0, 1.0);
    let new_knee = root + (along * cos + pole * (1.0 - cos * cos).sqrt()) * la;
    let new_end = root + along * dist;
    let first = mul(&arc(knee - root, new_knee - root), &turn(&pose[limb.upper]));
    let second = mul(&arc(end - knee, new_end - new_knee), &turn(&pose[limb.lower]));
    let last = turn(&pose[limb.end]);
    let moved = |rotation: &Mat4, i: usize, to: Vec3| about(rotation, s.head(i), to);
    let old: Vec<Mat4> = pose.to_vec();
    pose[limb.upper] = moved(&first, limb.upper, root);
    pose[limb.lower] = moved(&second, limb.lower, new_knee);
    pose[limb.end] = moved(&last, limb.end, new_end);
    // Whatever hangs from the limb goes along with it.
    for &i in s.order.iter().filter(|&&i| ![limb.upper, limb.lower, limb.end].contains(&i) && s.below(i, limb.upper)) {
        if let (Some(p), Some(back)) = (s.parent[i], s.parent[i].and_then(|p| inverse(&old[p]))) {
            pose[i] = mul(&pose[p], &mul(&back, &old[i]));
        }
    }
    (goal - new_end).len()
}

/// Which bone of `source` each bone of `target` follows.
fn pairs(target: &Rig, source: &Rig, map: &[(String, String)]) -> Result<BTreeMap<usize, usize>, String> {
    let find = |rig: &Rig, name: &str, whose: &str| {
        let i = rig.bones.iter().position(|b| b.name == name);
        i.ok_or_else(|| format!("map: {whose} has no bone '{name}'"))
    };
    let mut out = BTreeMap::new();
    for (to, from) in map {
        out.insert(find(target, to, "this rig")?, find(source, from, "the file")?);
    }
    let (here, there) = (crate::bone_names::humanoid(target), crate::bone_names::humanoid(source));
    for (i, bone) in target.bones.iter().enumerate() {
        if out.contains_key(&i) {
            continue;
        }
        let same = source.bones.iter().position(|b| b.name == bone.name);
        let role = here.get(&i).and_then(|role| there.iter().filter(|(_, r)| *r == role).map(|(j, _)| *j).min());
        if let Some(j) = role.or(same).filter(|j| !out.values().any(|used| used == j)) {
            out.insert(i, j);
        }
    }
    Ok(out)
}

fn limb(s: &Skeleton<'_>, roles: &BTreeMap<usize, Humanoid>, side: bool, leg: bool) -> Option<Limb> {
    let find = |want: Humanoid| roles.iter().find(|(_, r)| **r == want).map(|(i, _)| *i);
    let (upper, lower, end) = if leg {
        (Humanoid::UpperLeg(side), Humanoid::LowerLeg(side), Humanoid::Foot(side))
    } else {
        (Humanoid::UpperArm(side), Humanoid::LowerArm(side), Humanoid::Hand(side))
    };
    let out = Limb { upper: find(upper)?, lower: find(lower)?, end: find(end)?, tip: find(Humanoid::Toes(side)).filter(|_| leg) };
    (s.below(out.lower, out.upper) && s.below(out.end, out.lower)).then_some(out)
}

/// How the rest of bone `i` is turned to lie like the rest of its source `j`.
fn lay(t: &Skeleton<'_>, s: &Skeleton<'_>, pairs: &BTreeMap<usize, usize>, roles: &BTreeMap<usize, Humanoid>, facing: &Mat4, i: usize) -> Option<Mat4> {
    let j = pairs[&i];
    let role = roles.get(&i);
    // Upright in every rest pose; their slant is the character's build.
    if let Some(Humanoid::Hips | Humanoid::Torso(_) | Humanoid::Neck | Humanoid::Head | Humanoid::Shoulder(_)) = role {
        return Some(IDENTITY);
    }
    // The nearest mapped bone down the limb; for a hand, its middle finger.
    let mut next: Vec<usize> = pairs
        .iter()
        .filter(|&(&c, &d)| t.below(c, i) && s.below(d, j))
        .map(|(&c, _)| c)
        .filter(|&c| !pairs.keys().any(|&m| t.below(c, m) && t.below(m, i)))
        .collect();
    if next.len() > 1 {
        next.retain(|c| roles.get(c).is_some_and(|r| matches!(r, Humanoid::Finger(_, 2, _))));
    }
    let &[c] = next.as_slice() else { return None };
    let (here, there) = (t.head(c) - t.head(i), spin(facing, s.head(pairs[&c]) - s.head(j)));
    if here.len() < 1e-9 || there.len() < 1e-9 {
        return None;
    }
    // Soles are flat in both; only where the toes point differs.
    Some(if matches!(role, Some(Humanoid::Foot(_))) { yaw(here, there) } else { arc(here, there) })
}

/// A foot as it meets the ground: rolling over the spot under its ankle or under its toes.
struct Sole {
    ankle: Vec3,
    /// Where the toes point, at rest.
    ahead: Vec3,
    heel: Vec3,
    ball: Option<Vec3>,
}

impl Sole {
    /// `long` is the length of the leg. The ground is at height zero, unless the foot at rest is
    /// not near it.
    fn new(s: &Skeleton<'_>, leg: &Limb, long: f64) -> Self {
        let ankle = s.head(leg.end);
        let toes = leg.tip.map(|i| s.head(i));
        let low = toes.map_or(ankle.y, |t| t.y.min(ankle.y));
        let ground = if (0.0..0.3 * long).contains(&low) { 0.0 } else { low };
        let under = |v: Vec3| Vec3::new(v.x, ground, v.z);
        let ahead = toes.map_or(Vec3::new(0.0, 0.0, 1.0), |t| t - ankle);
        Self { ankle, ahead, heel: under(ankle), ball: toes.map(under) }
    }

    fn heading(&self, pose: &Mat4) -> Mat4 {
        yaw(self.ahead, spin(&turn(pose), self.ahead))
    }

    /// How much the foot stands on its ball, 0 to 1. The change is within a degree of lying flat,
    /// where both spots tell the same.
    fn on_ball(&self, pose: &Mat4) -> f64 {
        let flat = Vec3::new(self.ahead.x, 0.0, self.ahead.z);
        if self.ball.is_none() || flat.len() < 1e-9 {
            return 0.0;
        }
        let down = (-spin(&turn(pose), flat.normalized()).y).clamp(-1.0, 1.0).asin().to_degrees();
        down.clamp(0.0, 1.0)
    }

    /// The spot under the toes or the ankle.
    fn spot(&self, ball: bool) -> Vec3 {
        self.ball.filter(|_| ball).unwrap_or(self.heel)
    }

    /// Where the ankle would be with the foot laid flat about a spot that stays where it is.
    fn flat_ankle(&self, pose: &Mat4, ball: bool) -> Vec3 {
        let spot = self.spot(ball);
        spin(pose, spot) - spin(&self.heading(pose), spot - self.ankle)
    }

    /// The ankle that puts the spot where laying the foot flat would give `flat`.
    fn ankle_for(&self, pose: &Mat4, ball: bool, flat: Vec3) -> Vec3 {
        let arm = self.spot(ball) - self.ankle;
        flat + spin(&self.heading(pose), arm) - spin(&turn(pose), arm)
    }
}

impl Rig {
    /// Take `clip` of `source` over to this skeleton. `k` is metres per model unit, and `markers`
    /// gives a marker's rest place in glTF terms and the bone it hangs from.
    pub fn retarget(
        &mut self,
        clip: &str,
        source: &Rig,
        options: &RetargetOptions,
        k: f64,
        markers: &Markers<'_>,
    ) -> Result<Retargeted, String> {
        let from = source.anims.get(clip).ok_or_else(|| {
            let names: Vec<&str> = source.anims.keys().map(String::as_str).collect();
            format!("the file has no clip '{clip}'; it has: {}", names.join(", "))
        })?;
        let name = options.name.clone().unwrap_or_else(|| clip.to_string());
        if self.anims.contains_key(&name) {
            return Err(format!("this rig has a clip '{name}' already; give the new one another name=\"...\""));
        }
        let mut done = Retargeted { clip: name.clone(), scale: 1.0, ..Retargeted::default() };
        let (t, s) = (Skeleton::new(self, k)?, Skeleton::new(source, k)?);
        let pairs = pairs(self, source, &options.map)?;
        if pairs.is_empty() {
            return Err("no bone of this rig matches one of the file; say which belong together with map=[(\"Hips\", \"pelvis\"), ...]".into());
        }
        done.bones = pairs.len();
        done.unused = from
            .loaded
            .keys()
            .filter(|n| !pairs.values().any(|&j| source.bones[j].name == **n))
            .cloned()
            .collect();

        // Onto the same skeleton there is nothing to work out: the keys are the result.
        let same = self.bones.len() == source.bones.len()
            && pairs.len() == self.bones.len()
            && pairs.iter().all(|(&i, &j)| {
                let close = |a: &Mat4, b: &Mat4| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6);
                self.bones[i].name == source.bones[j].name
                    && self.bones[i].parent == source.bones[j].parent
                    && close(&t.rest[i], &s.rest[j])
            });
        let new = if same && options.hands.is_empty() {
            Clip { loaded: from.loaded.clone(), ..Clip::default() }
        } else {
            self.follow(from, &t, &s, &pairs, options, markers, &mut done)?
        };
        if self.armature.is_none() {
            // Loaded keys are in metres, so the rig has to know its unit.
            self.armature = Some(Armature { name: "Skeleton".into(), world: IDENTITY, metres: k });
        }
        self.anims.insert(name, new);
        Ok(done)
    }

    #[expect(clippy::too_many_arguments, reason = "one call site; the two halves of retarget")]
    fn follow(
        &self,
        from: &Clip,
        t: &Skeleton<'_>,
        s: &Skeleton<'_>,
        pairs: &BTreeMap<usize, usize>,
        options: &RetargetOptions,
        markers: &Markers<'_>,
        done: &mut Retargeted,
    ) -> Result<Clip, String> {
        let roles = crate::bone_names::humanoid(self);
        // Roles of the source as its bones are mapped, so `map` can name bones no rule knows.
        let there: BTreeMap<usize, Humanoid> = pairs.iter().filter_map(|(i, &j)| Some((j, *roles.get(i)?))).collect();
        let legs: Vec<(Limb, Limb)> =
            [false, true].iter().filter_map(|&side| Some((limb(t, &roles, side, true)?, limb(s, &there, side, true)?))).collect();

        // Which way each character faces, from one hip to the other.
        let facing = match legs.as_slice() {
            [(a, x), (b, y)] => yaw(s.head(y.upper) - s.head(x.upper), t.head(b.upper) - t.head(a.upper)),
            _ => IDENTITY,
        };
        // A few degrees are how the rigs were built, not another way of facing.
        let facing = if facing[0][0] > 5f64.to_radians().cos() { IDENTITY } else { facing };
        let unface = inverse(&facing).unwrap_or(IDENTITY);
        let mean = |f: &dyn Fn(&(Limb, Limb)) -> f64| legs.iter().map(f).sum::<f64>() / legs.len().max(1) as f64;
        // Leg bones stand higher above the ankles in a straight rest pose than in a bent one.
        let mut rise = 0.0;
        if !legs.is_empty() {
            done.scale = mean(&|(a, _)| a.length(t)) / mean(&|(_, b)| b.length(s)).max(1e-9);
            let stand = |s: &Skeleton<'_>, l: &Limb| s.head(l.upper).y - s.head(l.end).y;
            rise = done.scale * mean(&|(_, b)| stand(s, b)) - mean(&|(a, _)| stand(t, a));
        }
        let scale = done.scale;
        let carried = |pose: &Mat4, j: usize| spin(&facing, spin(pose, s.head(j)) - s.head(j)) * scale;

        let mut lies: HashMap<usize, Mat4> = HashMap::new();
        for &i in t.order.iter().filter(|i| pairs.contains_key(i)) {
            let lie = lay(t, s, pairs, &roles, &facing, i).unwrap_or_else(|| {
                // The end of a limb stays in line with it.
                let mut up = t.parent[i];
                while let Some(p) = up {
                    if let Some(lie) = lies.get(&p) {
                        return *lie;
                    }
                    up = t.parent[p];
                }
                IDENTITY
            });
            lies.insert(i, lie);
        }
        let hips = roles.iter().find(|(i, r)| **r == Humanoid::Hips && pairs.contains_key(i)).map(|(i, _)| *i);
        // The hips move, and so does any mapped root above them or beside them.
        let moves = |i: usize| Some(i) == hips || (pairs.contains_key(&i) && t.parent[i].is_none());

        let hands: Vec<(Limb, Vec3, Option<usize>, String)> = options
            .hands
            .iter()
            .map(|(hand, marker)| {
                let end = self.bones.iter().position(|b| b.name == *hand).ok_or_else(|| format!("hands: unknown bone '{hand}'"))?;
                let lower = t.parent[end].ok_or_else(|| format!("hands: '{hand}' has no arm above it"))?;
                let upper = t.parent[lower].ok_or_else(|| format!("hands: '{hand}' has no arm above it"))?;
                let (at, bone) = markers(marker).ok_or_else(|| format!("hands: no marker is called '{marker}'"))?;
                let bone = bone.and_then(|b| self.bones.iter().position(|x| x.name == b));
                if bone.is_some_and(|b| b == upper || t.below(b, upper)) {
                    return Err(format!("hands: marker '{marker}' hangs from the arm of '{hand}' itself"));
                }
                Ok((Limb { upper, lower, end, tip: None }, vec(at), bone, hand.clone()))
            })
            .collect::<Result<_, String>>()?;
        let mut short = vec![0.0f64; hands.len()];

        let soles: Vec<(Sole, Sole)> =
            legs.iter().map(|(a, b)| (Sole::new(t, a, a.length(t)), Sole::new(s, b, b.length(s)))).collect();
        // The laid-flat ankle of the source, taken over here.
        let flat = |here: &Sole, there: &Sole, now: &Mat4, ball: bool| {
            here.ankle + spin(&facing, there.flat_ankle(now, ball) - there.ankle) * scale
        };
        let ball_of = |here: &Sole, there: &Sole, now: &Mat4| if here.ball.is_some() { there.on_ball(now) } else { 0.0 };

        let mut times: Vec<f64> = from.loaded.values().flatten().flat_map(|c| c.times.iter().map(|t| f64::from(*t))).collect();
        let last = times.iter().copied().fold(0.0, f64::max);
        if last * FPS > MAX_FRAMES as f64 {
            return Err("the clip is too long".into());
        }
        let first = times.iter().copied().fold(last, f64::min);
        times.extend((0..=(last * FPS) as usize).map(|f| f as f64 / FPS).filter(|t| *t > first));
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        if times.is_empty() {
            return Err("the clip has no bone keys".into());
        }

        let solve = |time: f64, short: &mut [f64]| -> Vec<Mat4> {
            let now = s.pose(from, time);
            let mut pose = vec![IDENTITY; t.rest.len()];
            for &i in &t.order {
                let up = t.parent[i].map_or(IDENTITY, |p| pose[p]);
                pose[i] = match pairs.get(&i) {
                    None => up,
                    Some(&j) => {
                        let spun = mul(&mul(&facing, &turn(&now[j])), &unface);
                        let at = if moves(i) {
                            let lift = if Some(i) == hips { rise } else { 0.0 };
                            t.head(i) + carried(&now[j], j) + Vec3::new(0.0, lift, 0.0)
                        } else {
                            spin(&up, t.head(i))
                        };
                        about(&mul(&spun, &lies[&i]), t.head(i), at)
                    }
                };
            }
            if !options.free_feet {
                let goals: Vec<Vec3> = legs
                    .iter()
                    .zip(&soles)
                    .map(|((a, b), (here, there))| {
                        let (now, own) = (&now[b.end], &pose[a.end]);
                        let share = ball_of(here, there, now);
                        let [heel, ball] = [false, true].map(|ball| here.ankle_for(own, ball, flat(here, there, now, ball)));
                        heel + (ball - heel) * share
                    })
                    .collect();
                // Hips of another width can leave a foot just out of reach at full stride. They
                // sink as far as it takes, as a leg that cannot reach would drag its foot.
                let sink = legs.iter().zip(&goals).fold(0.0f64, |most, ((a, _), goal)| {
                    let (top, length) = (spin(&pose[a.upper], t.head(a.upper)), a.length(t) * (1.0 - 2e-6));
                    let up = length * length - (top.x - goal.x).powi(2) - (top.z - goal.z).powi(2);
                    most.max(top.y - goal.y - up.max(0.0).sqrt())
                });
                if let Some(hips) = hips.filter(|_| sink > 0.0) {
                    for i in (0..pose.len()).filter(|&i| i == hips || t.below(i, hips)) {
                        pose[i][1][3] -= sink;
                    }
                }
                for ((a, _), goal) in legs.iter().zip(goals) {
                    let forward = a.tip.map_or(Vec3::new(0.0, 0.0, 1.0), |tip| spin(&turn(&pose[a.end]), t.head(tip) - t.head(a.end)));
                    reach(t, *a, &mut pose, goal, forward);
                }
            }
            for (n, (arm, at, bone, _)) in hands.iter().enumerate() {
                let goal = bone.map_or(*at, |b| spin(&pose[b], *at));
                short[n] = short[n].max(reach(t, *arm, &mut pose, goal, Vec3::new(0.0, 0.0, -1.0)));
            }
            pose
        };

        let mut keys: BTreeMap<usize, (Vec<f32>, Vec<f32>)> = BTreeMap::new();
        let turned: Vec<usize> = t.order.iter().copied().filter(|i| pairs.contains_key(i) || hands.iter().any(|h| [h.0.upper, h.0.lower, h.0.end].contains(i))).collect();
        for &time in &times {
            let pose = solve(time, &mut short);
            for &i in &turned {
                let world = |i: usize| mul(&pose[i], &t.rest[i]);
                let parent = t.parent[i].map_or_else(|| self.armature_world(), world);
                let (at, mut q, _) = decompose(&mul(&inverse(&parent).ok_or("a bone has no size")?, &world(i)));
                let (turns, places) = keys.entry(i).or_default();
                if let Some(before) = turns.last_chunk::<4>() {
                    if before.iter().zip(q).map(|(a, b)| f64::from(*a) * b).sum::<f64>() < 0.0 {
                        q = q.map(|v| -v);
                    }
                }
                turns.extend(q.map(|v| v as f32));
                if moves(i) {
                    places.extend(at.map(|v| v as f32));
                }
            }
        }
        let mut out = Clip::default();
        let stamps: Vec<f32> = times.iter().map(|t| *t as f32).collect();
        for (i, (turns, places)) in keys {
            let channel = |path: &str, values: Vec<f32>| {
                Arc::new(Channel { path: path.into(), interpolation: "LINEAR".into(), times: stamps.clone(), values })
            };
            let mut channels = vec![channel("rotation", turns)];
            if !places.is_empty() {
                channels.push(channel("translation", places));
            }
            out.loaded.insert(self.bones[i].name.clone(), channels);
        }
        done.short = hands.iter().zip(&short).filter(|(_, s)| **s > 1e-4).map(|(h, s)| (h.3.clone(), s * 1000.0)).collect();
        done.slide_mm = (!legs.is_empty()).then(|| {
            // Measured on the written keys, also half way between them.
            let checks: Vec<f64> = times.iter().copied().chain(times.windows(2).map(|w| (w[0] + w[1]) / 2.0)).collect();
            let frames: Vec<(Vec<Mat4>, Vec<Mat4>)> = checks.iter().map(|&time| (s.pose(from, time), t.pose(&out, time))).collect();
            let mut worst = 0.0f64;
            for ((a, b), (here, there)) in legs.iter().zip(&soles) {
                let seen: Vec<(f64, Vec3)> = frames
                    .iter()
                    .map(|(now, own)| {
                        let (now, own) = (&now[b.end], &own[a.end]);
                        let ball = ball_of(here, there, now) > 0.5;
                        let gone = here.flat_ankle(own, ball) - flat(here, there, now, ball);
                        (spin(now, there.spot(ball)).y, gone)
                    })
                    .collect();
                let low = seen.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
                for (height, gone) in seen {
                    if height < low + 0.03 * b.length(s) {
                        worst = worst.max(gone.x.hypot(gone.z) * 1000.0);
                    }
                }
            }
            worst
        });
        Ok(out)
    }
}

impl Scene {
    /// Take `clip` of the skinned file `path` over to this scene's rig.
    pub fn retarget(&mut self, clip: &str, path: &str, options: &RetargetOptions) -> Result<Retargeted, SceneError> {
        if self.rig.is_empty() {
            return Err(SceneError::OpFailed("retarget needs a skeleton: define bones or load_rig first".into()));
        }
        let k = self.unit.meters_per_unit();
        let source = {
            let bytes = self.glb_source(path).map_err(SceneError::OpFailed)?;
            crate::rig_import::read_rig(&bytes, k).map_err(SceneError::OpFailed)?.0
        };
        let mut rig = std::mem::take(&mut self.rig);
        let markers = |name: &str| {
            let marker = self.markers().get(name)?;
            let at = to_gltf(&Vec3::euler_xyz_deg_matrix(0.0, 0.0, 0.0), marker.at.to_array(), k);
            Some((place(&at).to_array(), marker.bone.clone()))
        };
        let done = rig.retarget(clip, &source, options, k, &markers);
        self.rig = rig;
        done.map_err(SceneError::OpFailed)
    }
}
