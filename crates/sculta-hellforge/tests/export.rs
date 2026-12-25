//! Export onto a made-up skeleton with turned and scaled joints.

#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use sculta_core::Scene;
use sculta_hellforge::{export, Axes, Export, Options, Skeleton};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};

/// Z-up, inside the helper nodes a game export wraps around `root`. `bolt` is turned a quarter
/// about Z, `drum` is turned and scaled, `mirror` is mirrored, `lever` sits under a turned joint.
const SKELETON: &str = r#"{"asset":{"version":"2.0"},"nodes":[
{"name":"Wrapper","rotation":[-0.70710678,0,0,0.70710678],"children":[1]},
{"name":"root","children":[2]},
{"name":"boss","translation":[0,0,0.05],"children":[3,4,5,6,8]},
{"name":"attach_muzzle","translation":[0,0.52,0.03]},
{"name":"bolt","translation":[0.028,0.06,0.03],"rotation":[0,0,0.70710678,0.70710678],"children":[7]},
{"name":"drum","translation":[0,0.12,-0.04],"rotation":[0,0.38268343,0,0.92387953],"scale":[1,2,0.5]},
{"name":"mirror","translation":[-0.1,0,0],"scale":[-1,1,1]},
{"name":"lever","translation":[0.1,0,0],"rotation":[0.17364818,0,0,0.98480775]},
{"name":"old_mesh","mesh":0}]}"#;

const MODEL: &str = r#"
units("m")
hull = box(0.05, 0.4, 0.1, at=(0, 0, 0.05)) | mat("iron", color=(0.3, 0.3, 0.3))
knob = cyl(0.01, 0.06, segs=16, axis="y") | move(0.028, 0.06, 0.08) | mat("gold", color=(0.6, 0.4, 0.1))
can = box(0.06, 0.05, 0.08, at=(0.01, 0.12, 0.02)) | smooth(35)
plate = box(0.02, 0.1, 0.03, at=(-0.12, 0.02, 0.05))
bone("root", "", (0, 0, 0), (0, 0, 0.05))
bone("boss", "root", (0, 0, 0.05), (0, 0.1, 0.05))
bone("bolt", "boss", (0.028, 0.06, 0.08), (0.028, 0.03, 0.08))
bone("drum", "boss", (0, 0.12, 0.01), (0, 0.12, 0.05))
bone("mirror", "boss", (-0.1, 0, 0.05), (-0.1, 0.1, 0.05))
bind("hull", "boss")
bind("knob", "bolt")
bind("can", "drum")
bind("plate", "mirror")
"#;

fn scene(src: &str) -> Scene {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, src).expect("script evaluates");
    scene
}

fn skeleton() -> Skeleton {
    Skeleton::read(SKELETON.as_bytes(), None, None).unwrap()
}

/// A small atlas, where the gaps between islands count most.
fn options() -> Options {
    Options { body: Some("boss".into()), atlas_size: 256, ..Options::default() }
}

fn run(src: &str) -> Export {
    export(&scene(src), &skeleton(), &options()).unwrap()
}

fn error(src: &str) -> String {
    export(&scene(src), &skeleton(), &options()).expect_err("export is refused")
}

type M = [[f64; 4]; 4];

fn mul(a: &M, b: &M) -> M {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|i| a[r][i] * b[i][c]).sum()))
}

fn list<const N: usize>(v: &Value, or: [f64; N]) -> [f64; N] {
    if v.is_null() { or } else { std::array::from_fn(|i| v[i].as_f64().unwrap()) }
}

fn local(n: &Value) -> M {
    let t = list(&n["translation"], [0.0; 3]);
    let [x, y, z, w] = list(&n["rotation"], [0.0, 0.0, 0.0, 1.0]);
    let s = list(&n["scale"], [1.0; 3]);
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    std::array::from_fn(|i| std::array::from_fn(|j| match (i, j) {
        (3, 3) => 1.0,
        (3, _) => 0.0,
        (_, 3) => t[i],
        _ => r[i][j] * s[j],
    }))
}

struct Glb {
    json: Value,
    bin: Vec<u8>,
}

impl Glb {
    fn new(glb: &[u8]) -> Self {
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        let json: Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        let bin = glb[28 + len..].to_vec();
        assert_eq!(json["buffers"][0]["byteLength"], bin.len());
        Self { json, bin }
    }

    fn nodes(&self) -> &Vec<Value> {
        self.json["nodes"].as_array().unwrap()
    }

    fn index(&self, name: &str) -> usize {
        self.nodes().iter().position(|n| n["name"] == name).unwrap_or_else(|| panic!("no node {name}"))
    }

    fn node(&self, name: &str) -> &Value {
        &self.nodes()[self.index(name)]
    }

    fn parent(&self, i: usize) -> Option<usize> {
        self.nodes().iter().position(|n| n["children"].as_array().is_some_and(|c| c.contains(&json!(i))))
    }

    fn parent_name(&self, name: &str) -> &str {
        self.nodes()[self.parent(self.index(name)).unwrap()]["name"].as_str().unwrap()
    }

    fn world(&self, name: &str) -> M {
        let mut i = self.index(name);
        let mut m = local(&self.nodes()[i]);
        while let Some(p) = self.parent(i) {
            m = mul(&local(&self.nodes()[p]), &m);
            i = p;
        }
        m
    }

    fn prim(&self, node: &str) -> &Value {
        let mesh = &self.json["meshes"][self.node(node)["mesh"].as_u64().unwrap() as usize];
        assert_eq!(mesh["primitives"].as_array().unwrap().len(), 1);
        &mesh["primitives"][0]
    }

    fn bytes(&self, accessor: &Value, size: usize) -> Vec<[u8; 4]> {
        let acc = &self.json["accessors"][accessor.as_u64().unwrap() as usize];
        let view = &self.json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize;
        let count = acc["count"].as_u64().unwrap() as usize * size;
        self.bin[at..at + count * 4].chunks_exact(4).map(|b| b.try_into().unwrap()).collect()
    }

    fn floats<const N: usize>(&self, node: &str, attribute: &str) -> Vec<[f64; N]> {
        let all = self.bytes(&self.prim(node)["attributes"][attribute], N);
        all.chunks_exact(N).map(|c| std::array::from_fn(|i| f64::from(f32::from_le_bytes(c[i])))).collect()
    }

    fn triangles(&self, node: &str) -> Vec<[usize; 3]> {
        let all = self.bytes(&self.prim(node)["indices"], 1);
        all.chunks_exact(3).map(|c| std::array::from_fn(|i| u32::from_le_bytes(c[i]) as usize)).collect()
    }

    /// Vertices of a mesh node where the joints put them, back on Z-up axes.
    fn placed(&self, node: &str) -> Vec<[f64; 3]> {
        let m = self.world(node);
        self.floats::<3>(node, "POSITION").iter().map(|p| {
            let q: [f64; 3] = std::array::from_fn(|r| (0..3).map(|i| m[r][i] * p[i]).sum::<f64>() + m[r][3]);
            [q[0], -q[2], q[1]]
        }).collect()
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn close(a: &[f64], b: &[f64], eps: f64) {
    assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < eps), "{a:?} is not {b:?}");
}

fn bounds(points: &[[f64; 3]]) -> [f64; 6] {
    std::array::from_fn(|i| {
        let axis = points.iter().map(|p| p[i % 3]);
        if i < 3 { axis.fold(f64::INFINITY, f64::min) } else { axis.fold(f64::NEG_INFINITY, f64::max) }
    })
}

#[test]
fn joints_keep_their_own_place_turn_and_scale() {
    let g = Glb::new(&run(MODEL).glb);
    let q = std::f64::consts::FRAC_1_SQRT_2;
    close(&list::<3>(&g.node("bolt")["translation"], [9.0; 3]), &[0.028, 0.03, -0.06], 1e-9);
    close(&list::<4>(&g.node("bolt")["rotation"], [9.0; 4]), &[0.0, q, 0.0, q], 1e-7);
    close(&list::<4>(&g.node("drum")["rotation"], [9.0; 4]), &[0.0, 0.0, -0.38268343, 0.92387953], 1e-7);
    close(&list::<3>(&g.node("drum")["scale"], [9.0; 3]), &[1.0, 0.5, 2.0], 1e-9);
    assert!(g.node("root")["rotation"].is_null(), "the wrapper's turn is not carried over");
}

#[test]
fn every_joint_of_the_skeleton_is_written_under_its_parent() {
    let out = run(MODEL);
    let g = Glb::new(&out.glb);
    for (joint, parent) in [("boss", "root"), ("attach_muzzle", "boss"), ("lever", "bolt"), ("mirror", "boss")] {
        assert_eq!(g.parent_name(joint), parent);
    }
    assert_eq!(out.report.joints, 7);
    assert_eq!(g.json["scenes"][0]["nodes"], json!([g.index("root")]));
}

#[test]
fn helper_nodes_and_meshes_of_the_skeleton_file_are_left_out() {
    let g = Glb::new(&run(MODEL).glb);
    assert!(g.nodes().iter().all(|n| n["name"] != "Wrapper" && n["name"] != "old_mesh"));
}

#[test]
fn each_part_hangs_under_its_joint_and_stays_in_place() {
    let g = Glb::new(&run(MODEL).glb);
    for (node, joint, want) in [
        ("body", "boss", [-0.025, -0.2, 0.0, 0.025, 0.2, 0.1]),
        ("mesh_bolt", "bolt", [0.018, 0.03, 0.07, 0.038, 0.09, 0.09]),
        ("mesh_drum", "drum", [-0.02, 0.095, -0.02, 0.04, 0.145, 0.06]),
        ("mesh_mirror", "mirror", [-0.13, -0.03, 0.035, -0.11, 0.07, 0.065]),
    ] {
        assert_eq!(g.parent_name(node), joint);
        let n = g.node(node);
        assert!(["translation", "rotation", "scale", "skin"].iter().all(|k| n[*k].is_null()), "{n}");
        close(&bounds(&g.placed(node)), &want, 1e-6);
    }
}

#[test]
fn faces_and_normals_point_outward_also_under_turned_scaled_and_mirrored_joints() {
    let g = Glb::new(&run(MODEL).glb);
    for node in ["body", "mesh_bolt", "mesh_drum", "mesh_mirror"] {
        let (points, normals, m) = (g.placed(node), g.floats::<3>(node, "NORMAL"), g.world(node));
        let b = bounds(&points);
        let middle: [f64; 3] = std::array::from_fn(|i| (b[i] + b[i + 3]) * 0.5);
        // A mirrored node shows its triangles the other way round (glTF 2.0, 3.7.4).
        let det = dot([m[0][0], m[0][1], m[0][2]], cross([m[1][0], m[1][1], m[1][2]], [m[2][0], m[2][1], m[2][2]]));
        for t in g.triangles(node) {
            let [p, q, r] = t.map(|i| points[i]);
            let face = cross(sub(q, p), sub(r, p)).map(|v| v * det.signum());
            assert!(dot(face, sub(p, middle)) > 0.0, "{node}: face turned inward");
            for i in t {
                let n = normals[i];
                assert!((dot(n, n) - 1.0).abs() < 1e-5, "{node}: normal length");
                // Normals go by the inverse transpose, so test them against the triangle's own edges.
                let raw = t.map(|i| g.floats::<3>(node, "POSITION")[i]);
                if node != "mesh_bolt" {
                    assert!(dot(n, sub(raw[1], raw[0])).abs() < 1e-6 && dot(n, sub(raw[2], raw[0])).abs() < 1e-6);
                }
                let own = cross(sub(raw[1], raw[0]), sub(raw[2], raw[0]));
                assert!(dot(n, own) > 0.0, "{node}: normal turned inward");
            }
        }
    }
}

#[test]
fn meshes_have_three_uv_sets_and_one_named_material() {
    let g = Glb::new(&run(MODEL).glb);
    assert_eq!(g.json["materials"].as_array().unwrap().len(), 1);
    assert_eq!(g.json["materials"][0]["name"], "m_weapon");
    for absent in ["skins", "animations", "images", "textures"] {
        assert!(g.json[absent].is_null(), "{absent}");
    }
    for node in ["body", "mesh_bolt", "mesh_drum", "mesh_mirror"] {
        assert_eq!(g.prim(node)["material"], 0);
        let uv0 = g.floats::<2>(node, "TEXCOORD_0");
        assert!(uv0.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(uv0.len(), g.floats::<3>(node, "POSITION").len());
        // Outside 0..1, where the weapon material draws no decal.
        assert!(g.floats::<2>(node, "TEXCOORD_2").iter().all(|uv| *uv == [2.0, 2.0]));
    }
}

#[test]
fn detail_uvs_have_one_unit_per_metre_of_the_placed_model() {
    let g = Glb::new(&run(MODEL).glb);
    for node in ["body", "mesh_drum"] {
        let (points, uv) = (g.placed(node), g.floats::<2>(node, "TEXCOORD_1"));
        let (mut surface, mut chart) = (0.0, 0.0);
        for [a, b, c] in g.triangles(node) {
            let n = cross(sub(points[b], points[a]), sub(points[c], points[a]));
            surface += dot(n, n).sqrt();
            chart += ((uv[b][0] - uv[a][0]) * (uv[c][1] - uv[a][1]) - (uv[b][1] - uv[a][1]) * (uv[c][0] - uv[a][0])).abs();
        }
        assert!((chart / surface - 1.0).abs() < 1e-3, "{node}: {}", chart / surface);
    }
}

#[test]
fn a_joint_that_the_skeleton_lacks_is_added_on_the_models_axes() {
    let src = format!(
        "{MODEL}\nflap = box(0.02, 0.02, 0.02, at=(0.1, 0.1, 0.1))\n\
         bone(\"flap_hinge\", \"bolt\", (0.1, 0.1, 0.09), (0.1, 0.1, 0.12))\nbind(\"flap\", \"flap_hinge\")\n\
         marker(\"attach_lamp\", at=(0.1, 0.1, 0.11), bone=\"flap_hinge\")\n"
    );
    let out = run(&src);
    let g = Glb::new(&out.glb);
    assert_eq!(out.report.added_joints, ["flap_hinge", "attach_lamp"]);
    assert_eq!(g.parent_name("flap_hinge"), "bolt");
    assert_eq!(g.parent_name("attach_lamp"), "flap_hinge");
    let m = g.world("flap_hinge");
    for (row, want) in m.iter().zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]) {
        close(&row[..3], &want, 1e-6);
    }
    close(&[m[0][3], m[1][3], m[2][3]], &[0.1, 0.09, -0.1], 1e-6);
    close(&bounds(&g.placed("mesh_flap_hinge")), &[0.09, 0.09, 0.09, 0.11, 0.11, 0.11], 1e-6);
}

#[test]
fn a_new_joint_that_would_be_sheared_is_refused() {
    let src = format!("{MODEL}\nbone(\"tab\", \"drum\", (0, 0.1, 0), (0, 0.1, 0.1))\n");
    assert!(error(&src).contains("'tab'"), "{}", error(&src));
}

#[test]
fn a_script_bone_away_from_its_joint_is_reported_and_the_joint_wins() {
    let src = MODEL.replace("(0.028, 0.06, 0.08), (0.028, 0.03", "(0.028, 0.07, 0.08), (0.028, 0.03");
    let out = run(&src);
    let moved: Vec<_> = out.report.moved.iter().map(|m| m.joint.as_str()).collect();
    assert_eq!(moved, ["bolt"]);
    assert!((out.report.moved[0].metres - 0.01).abs() < 1e-6);
    let g = Glb::new(&out.glb);
    close(&list::<3>(&g.node("bolt")["translation"], [9.0; 3]), &[0.028, 0.03, -0.06], 1e-9);
    close(&bounds(&g.placed("mesh_bolt")), &[0.018, 0.03, 0.07, 0.038, 0.09, 0.09], 1e-6);
}

#[test]
fn parts_that_would_get_lost_or_bend_are_refused() {
    let loose = format!("{MODEL}\nloose = box(1, 1, 1)\n");
    assert!(error(&loose).contains("loose"), "{}", error(&loose));
    let bent = MODEL.replace("bind(\"hull\", \"boss\")", "bind(\"hull\", [\"boss\", \"bolt\"])");
    assert!(error(&bent).contains("hull"), "{}", error(&bent));
}

#[test]
fn a_new_joint_without_a_parent_is_refused() {
    let src = format!("{MODEL}\nbone(\"stray\", \"\", (0, 0, 0), (0, 0, 1))\n");
    assert!(error(&src).contains("'stray'"), "{}", error(&src));
}

#[test]
fn names_that_the_game_would_mix_up_are_refused() {
    for twin in ["bolt.001", "bolt"] {
        let file = SKELETON.replace("\"lever\"", &format!("\"{twin}\""));
        let e = Skeleton::read(file.as_bytes(), None, None).expect_err("refused");
        assert!(e.contains("bolt"), "{e}");
    }
    let src = format!("{MODEL}\nbone(\"mesh_bolt\", \"boss\", (0, 0, 0), (0, 0, 1))\n");
    assert!(error(&src).contains("mesh_bolt"), "{}", error(&src));
}

#[test]
fn clips_are_counted_as_left_out() {
    let src = format!("{MODEL}\nkey(\"fire\", 0, \"bolt\", (0, 0, 0))\nkey(\"fire\", 0.1, \"bolt\", (0, 0, 30))\n");
    assert_eq!(run(&src).report.clips_left_out, 1);
}

#[test]
fn an_exported_model_works_as_the_skeleton_of_the_next() {
    let first = run(MODEL);
    let again = Skeleton::read(&first.glb, None, None).unwrap();
    let second = export(&scene(MODEL), &again, &options()).unwrap();
    assert_eq!(first.glb, second.glb);
}

#[test]
fn axes_and_root_can_be_given() {
    let yup = Skeleton::read(SKELETON.as_bytes(), Some("boss"), Some(Axes::YUp)).unwrap();
    let lines = yup.bone_lines();
    assert!(!lines.contains("\"root\""), "{lines}");
    // Y-up (0.028, 0.06, 0.03) + boss (0, 0, 0.05) is Z-up (0.028, -0.08, 0.06).
    assert!(lines.contains("bone(\"bolt\", \"boss\", (0.028, -0.08, 0.06)"), "{lines}");
    let missing = Skeleton::read(SKELETON.as_bytes(), Some("nope"), None).err().unwrap();
    assert!(missing.contains("nope"), "{missing}");
}

#[test]
fn bone_lines_put_a_script_on_the_joints() {
    let lines = skeleton().bone_lines();
    let src = format!("{lines}\nhull = box(0.1, 0.1, 0.1)\nbind(\"hull\", \"lever\")\n");
    let out = run(&src);
    assert_eq!((out.report.moved.len(), out.report.added_joints.len()), (0, 0));
    assert_eq!(out.report.meshes[0].joint, "lever");
}

#[test]
fn a_damaged_skeleton_file_is_an_error() {
    let looped = r#"{"nodes":[{"name":"root","children":[1]},{"name":"a","children":[1]}]}"#;
    let flat = r#"{"nodes":[{"name":"root","scale":[1,0,1]}]}"#;
    let matrix = r#"{"nodes":[{"name":"root","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}]}"#;
    for (file, word) in [(looped, "loop"), (flat, "scale"), (matrix, "matrix"), ("{}", "nodes"), ("glTF", "")] {
        let e = Skeleton::read(file.as_bytes(), None, None).expect_err("refused");
        assert!(e.contains(word), "{e}");
    }
}

/// Screws of one shape: `a`, `b` turned, and `c` with its own mirror image. `odd` has their
/// shape and another material.
const COPIES: &str = r#"
units("m")
hull = box(0.05, 0.4, 0.1, at=(0, 0, 0.05)) | mat("iron", color=(0.3, 0.3, 0.3))
_wedge = extrude2d([(0, 0), (0.03, 0), (0.03, 0.01), (0, 0.02)], 0, 0.012) | mat("steel", color=(0.5, 0.5, 0.5))
a = _wedge | move(0.1, 0, 0)
b = _wedge | rot(20, 40, 70) | move(0.2, 0.1, 0)
c = _wedge | move(0.01, 0, 0) | mirror("x") | move(0.3, 0, 0.1)
odd = _wedge | move(0.4, 0, 0) | mat("gold", color=(0.6, 0.4, 0.1))
bone("boss", "", (0, 0, 0.05), (0, 0.1, 0.05))
bone("bolt", "boss", (0.028, 0.06, 0.08), (0.028, 0.03, 0.08))
bone("drum", "boss", (0, 0.12, 0.01), (0, 0.12, 0.05))
bone("mirror", "boss", (-0.1, 0, 0.05), (-0.1, 0.1, 0.05))
bone("lever", "boss", (0.1, 0, 0.05), (0.1, 0.1, 0.05))
bind("hull", "boss")
bind("a", "bolt")
bind("b", "drum")
bind("c", "mirror")
bind("odd", "lever")
"#;

type UvTriangle = [[f64; 2]; 3];

fn uv_triangles(glb: &Glb, node: &str) -> Vec<UvTriangle> {
    let uv = glb.floats::<2>(node, "TEXCOORD_0");
    glb.triangles(node).iter().map(|t| t.map(|i| uv[i])).collect()
}

/// The places in the atlas that a mesh uses, in an order that does not depend on the mesh.
fn patch(glb: &Glb, node: &str) -> Vec<[i64; 2]> {
    let mut out: Vec<[i64; 2]> =
        uv_triangles(glb, node).iter().flatten().map(|c| c.map(|v| (v * 1e5).round() as i64)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Share of the atlas that `triangles` cover, and how many points two of them cover.
fn coverage(triangles: &[UvTriangle]) -> (f64, usize) {
    const SIDE: usize = 512;
    let mut hits = vec![0_u32; SIDE * SIDE];
    for t in triangles {
        let low: [usize; 2] = std::array::from_fn(|i| (t.iter().map(|c| c[i]).fold(1.0, f64::min) * SIDE as f64) as usize);
        let high: [usize; 2] = std::array::from_fn(|i| (t.iter().map(|c| c[i]).fold(0.0, f64::max) * SIDE as f64) as usize);
        for y in low[1]..=high[1].min(SIDE - 1) {
            for x in low[0]..=high[0].min(SIDE - 1) {
                let p = [x, y].map(|v| (v as f64 + 0.5) / SIDE as f64);
                let side = |i: usize| {
                    let (a, b) = (t[i], t[(i + 1) % 3]);
                    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
                };
                let s = [side(0), side(1), side(2)];
                if s.iter().all(|v| *v > 1e-9) || s.iter().all(|v| *v < -1e-9) {
                    hits[y * SIDE + x] += 1;
                }
            }
        }
    }
    let covered = hits.iter().filter(|h| **h > 0).count();
    (covered as f64 / hits.len() as f64, hits.iter().filter(|h| **h > 1).count())
}

#[test]
fn the_atlas_is_well_filled_and_no_two_faces_share_a_place() {
    let glb = Glb::new(&run(MODEL).glb);
    let all: Vec<UvTriangle> =
        ["body", "mesh_bolt", "mesh_drum", "mesh_mirror"].iter().flat_map(|n| uv_triangles(&glb, n)).collect();
    assert!(all.iter().flatten().flatten().all(|v| (0.0..=1.0).contains(v)));
    let (fill, twice) = coverage(&all);
    assert_eq!(twice, 0);
    assert!(fill > 0.7, "only {fill} of the atlas is used");
}

#[test]
fn a_bent_tube_does_not_run_over_itself_in_the_atlas() {
    let src = MODEL.replace(
        "plate = box(0.02, 0.1, 0.03, at=(-0.12, 0.02, 0.05))",
        "plate = sweep([(cos(rad(a * 60)) * 0.004, sin(rad(a * 60)) * 0.004) for a in range(6)], [(cos(rad(i * 30)) * 0.05, sin(rad(i * 30)) * 0.05, i * 0.002) for i in range(40)])",
    );
    assert_ne!(src, MODEL);
    assert_eq!(coverage(&uv_triangles(&Glb::new(&run(&src).glb), "mesh_mirror")).1, 0);
}

#[test]
fn turned_and_mirrored_copies_share_one_patch() {
    let done = run(COPIES);
    let glb = Glb::new(&done.glb);
    let first = patch(&glb, "mesh_bolt");
    assert_eq!(patch(&glb, "mesh_drum"), first);
    assert_eq!(patch(&glb, "mesh_mirror"), first);
    assert_eq!(done.report.atlas.shared_copies, 3);
}

#[test]
fn copies_show_the_same_place_of_the_patch_on_the_same_corner() {
    let glb = Glb::new(&run(COPIES).glb);
    // Distances between the corners tell which is which, however the copy is turned.
    let shape = |node: &str| {
        let uv = glb.floats::<2>(node, "TEXCOORD_0").into_iter().map(|c| c.map(|v| (v * 1e5).round() as i64));
        let corners: std::collections::BTreeMap<_, _> = uv.zip(glb.placed(node)).collect();
        let far = |a: [f64; 3], b: [f64; 3]| dot(sub(a, b), sub(a, b)).sqrt();
        corners.values().flat_map(|a| corners.values().map(|b| far(*a, *b)).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    let (turned, first) = (shape("mesh_drum"), shape("mesh_bolt"));
    assert_eq!(turned.len(), first.len());
    close(&turned, &first, 1e-6);
}

#[test]
fn the_same_shape_in_another_material_gets_its_own_patch() {
    let glb = Glb::new(&run(COPIES).glb);
    let (a, odd) = (patch(&glb, "mesh_bolt"), patch(&glb, "mesh_lever"));
    assert_eq!(a.len(), odd.len());
    assert!(odd.iter().all(|c| !a.contains(c)));
}

#[test]
fn loose_pieces_of_one_part_share_a_patch_too() {
    let src = COPIES.replace("bind(\"hull\"", "hull = union(hull, _wedge | move(0.1, 0.3, 0))\nbind(\"hull\"");
    let glb = Glb::new(&run(&src).glb);
    let hull = patch(&glb, "body");
    assert!(patch(&glb, "mesh_bolt").iter().all(|c| hull.contains(c)));
}

#[test]
fn the_report_tells_how_sharp_the_texture_is() {
    let done = run(MODEL);
    let atlas = &done.report.atlas;
    let glb = Glb::new(&done.glb);
    let all: Vec<UvTriangle> =
        ["body", "mesh_bolt", "mesh_drum", "mesh_mirror"].iter().flat_map(|n| uv_triangles(&glb, n)).collect();
    assert!((atlas.fill - coverage(&all).0).abs() < 0.02);
    // Pixels per metre, measured on the long side of the hull.
    let (at, uv) = (glb.placed("body"), glb.floats::<2>("body", "TEXCOORD_0"));
    let t = glb.triangles("body")[0];
    let (d, e) = (sub(at[t[0]], at[t[1]]), [uv[t[0]][0] - uv[t[1]][0], uv[t[0]][1] - uv[t[1]][1]]);
    let measured = 256.0 * e[0].hypot(e[1]) / dot(d, d).sqrt();
    assert!((atlas.pixels_per_metre / measured - 1.0).abs() < 0.05, "{} for {measured}", atlas.pixels_per_metre);
}

#[test]
fn an_atlas_size_that_no_texture_has_is_refused() {
    for size in [0, 1000, 16384] {
        let refused = export(&scene(MODEL), &skeleton(), &Options { atlas_size: size, ..options() });
        assert!(refused.expect_err("size is refused").contains("atlas size"), "{size}");
    }
}

#[test]
fn no_part_is_mirrored_in_the_atlas() {
    let glb = Glb::new(&run(MODEL).glb);
    let turns = |t: &UvTriangle| (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
    // The V of glTF runs down, so a face seen from outside runs the other way round. The joint
    // `mirror` turns its triangles once more.
    for (node, way) in [("body", -1.0), ("mesh_bolt", -1.0), ("mesh_drum", -1.0), ("mesh_mirror", 1.0)] {
        assert!(uv_triangles(&glb, node).iter().all(|t| turns(t) * way > -1e-12), "{node}");
    }
}
