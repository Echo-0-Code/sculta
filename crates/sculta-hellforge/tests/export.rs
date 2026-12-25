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

/// A small atlas, since every export also draws one.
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
