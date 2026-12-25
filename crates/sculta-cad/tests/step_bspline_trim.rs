//! An `EDGE_CURVE` may use only part of its B-spline: the end vertices say which part.

use sculta_cad::step_import::{import_step_bytes, StepImportedScene};
use sculta_core::invariants::MeshInvariants;

struct Spline {
    degree: usize,
    ctrl: Vec<[f64; 2]>,
    mults: Vec<usize>,
    knots: Vec<f64>,
    weights: Option<Vec<f64>>,
}

/// One profile edge, from `from` to the next edge's `from`. `spline: None` is a straight line.
/// `clockwise`: the curve's parameter runs against the counter-clockwise profile.
/// `backwards`: the `EDGE_CURVE` itself is written end vertex first.
struct Edge<'a> {
    from: [f64; 2],
    spline: Option<&'a Spline>,
    clockwise: bool,
    backwards: bool,
}

fn line(from: [f64; 2]) -> Edge<'static> {
    Edge {
        from,
        spline: None,
        clockwise: false,
        backwards: false,
    }
}

fn put(step: &mut String, body: String) -> usize {
    let id = step.matches(";\n#").count() + 1;
    step.push_str(&format!("#{id}={body};\n"));
    id
}

fn refs(ids: &[usize]) -> String {
    let ids: Vec<_> = ids.iter().map(|id| format!("#{id}")).collect();
    format!("({})", ids.join(","))
}

fn list<T: std::fmt::Display>(values: &[T]) -> String {
    let values: Vec<_> = values.iter().map(T::to_string).collect();
    format!("({})", values.join(","))
}

fn point(step: &mut String, [x, y]: [f64; 2], z: f64) -> usize {
    put(step, format!("CARTESIAN_POINT('',({x:.12},{y:.12},{z:.12}))"))
}

fn direction(step: &mut String, [x, y, z]: [f64; 3]) -> usize {
    put(step, format!("DIRECTION('',({x:.1},{y:.1},{z:.1}))"))
}

fn curve(step: &mut String, spline: Option<&Spline>, z: f64) -> usize {
    let Some(s) = spline else {
        return put(step, "LINE('',$,$)".into());
    };
    let ctrl: Vec<_> = s.ctrl.iter().map(|&p| point(step, p, z)).collect();
    let (degree, ctrl) = (s.degree, refs(&ctrl));
    let (mults, knots) = (list(&s.mults), list(&s.knots));
    let body = match &s.weights {
        None => format!(
            "B_SPLINE_CURVE_WITH_KNOTS('',{degree},{ctrl},.UNSPECIFIED.,.F.,.F.,{mults},{knots},.UNSPECIFIED.)"
        ),
        Some(w) => format!(
            "(BOUNDED_CURVE() B_SPLINE_CURVE({degree},{ctrl},.UNSPECIFIED.,.F.,.F.) \
             B_SPLINE_CURVE_WITH_KNOTS({mults},{knots},.UNSPECIFIED.) CURVE() \
             GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE({}) \
             REPRESENTATION_ITEM(''))",
            list(w)
        ),
    };
    put(step, body)
}

/// A face whose bounds are lists of `(EDGE_CURVE id, forward)`.
fn face(step: &mut String, bounds: &[Vec<(usize, bool)>], surface: usize) -> usize {
    let bounds: Vec<_> = bounds
        .iter()
        .map(|edges| {
            let oriented: Vec<_> = edges
                .iter()
                .map(|&(e, forward)| {
                    let o = if forward { ".T." } else { ".F." };
                    put(step, format!("ORIENTED_EDGE('',*,*,#{e},{o})"))
                })
                .collect();
            let l = put(step, format!("EDGE_LOOP('',{})", refs(&oriented)));
            put(step, format!("FACE_BOUND('',#{l},.T.)"))
        })
        .collect();
    put(
        step,
        format!("ADVANCED_FACE('',{},#{surface},.T.)", refs(&bounds)),
    )
}

/// Solid named `prism`: the counter-clockwise profile extruded over z in 0..1. A single edge is a
/// closed ring whose start and end are the same vertex.
fn prism(profile: &[Edge]) -> StepImportedScene {
    let mut step = String::from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n");
    let n = profile.len();
    let vertices: Vec<[usize; 2]> = profile
        .iter()
        .map(|e| {
            [0.0, 1.0].map(|z| {
                let p = point(&mut step, e.from, z);
                put(&mut step, format!("VERTEX_POINT('',#{p})"))
            })
        })
        .collect();
    // For each profile edge and level: the EDGE_CURVE and whether it runs along the profile.
    let rings: Vec<[(usize, bool); 2]> = (0..n)
        .map(|i| {
            [0, 1].map(|level| {
                let c = curve(&mut step, profile[i].spline, level as f64);
                let (mut a, mut b) = (vertices[i][level], vertices[(i + 1) % n][level]);
                let Edge {
                    clockwise,
                    backwards,
                    ..
                } = profile[i];
                if backwards {
                    std::mem::swap(&mut a, &mut b);
                }
                let sense = if backwards == clockwise { ".T." } else { ".F." };
                let e = put(&mut step, format!("EDGE_CURVE('',#{a},#{b},#{c},{sense})"));
                (e, !backwards)
            })
        })
        .collect();
    let mut faces = Vec::new();
    for (level, up) in [(0usize, -1.0), (1, 1.0)] {
        let o = point(&mut step, [0.0, 0.0], level as f64);
        let z = direction(&mut step, [0.0, 0.0, up]);
        let x = direction(&mut step, [1.0, 0.0, 0.0]);
        let at = put(&mut step, format!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"));
        let plane = put(&mut step, format!("PLANE('',#{at})"));
        let mut edges: Vec<_> = rings.iter().map(|r| r[level]).collect();
        if level == 0 {
            edges.reverse();
            edges.iter_mut().for_each(|e| e.1 = !e.1);
        }
        faces.push(face(&mut step, &[edges], plane));
    }
    let up = direction(&mut step, [0.0, 0.0, 1.0]);
    let vector = put(&mut step, format!("VECTOR('',#{up},1.)"));
    let rails: Vec<_> = vertices
        .iter()
        .map(|&[a, b]| {
            let line = curve(&mut step, None, 0.0);
            put(&mut step, format!("EDGE_CURVE('',#{a},#{b},#{line},.T.)"))
        })
        .collect();
    for i in 0..n {
        let surface = put(
            &mut step,
            format!("SURFACE_OF_LINEAR_EXTRUSION('',$,#{vector})"),
        );
        let [(bottom, along), (top, _)] = rings[i];
        let bounds = if n == 1 {
            vec![vec![(bottom, along)], vec![(top, !along)]]
        } else {
            vec![vec![
                (bottom, along),
                (rails[(i + 1) % n], true),
                (top, !along),
                (rails[i], false),
            ]]
        };
        faces.push(face(&mut step, &bounds, surface));
    }
    let shell = put(&mut step, format!("CLOSED_SHELL('',{})", refs(&faces)));
    put(&mut step, format!("MANIFOLD_SOLID_BREP('prism',#{shell})"));
    step.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    import_step_bytes(step.as_bytes()).expect("import prism")
}

fn assert_solid(label: &str, imported: &StepImportedScene, area: f64) {
    assert!(
        imported.is_watertight(),
        "{label}: {:?}",
        imported.defect_summary()
    );
    let inv = MeshInvariants::compute(imported.scene.get_part("prism").expect("prism part"));
    assert!(inv.is_valid_solid(), "{label}: invalid solid: {inv:?}");
    assert!(
        (inv.signed_volume - area).abs() < 0.015 * area,
        "{label}: volume {} vs {area}",
        inv.signed_volume
    );
}

fn has_vertex(imported: &StepImportedScene, [x, y]: [f64; 2]) -> bool {
    let mesh = imported.scene.get_part("prism").expect("prism part");
    mesh.verts
        .iter()
        .any(|v| (v.x - x).abs() < 1e-6 && (v.y - y).abs() < 1e-6)
}

/// An arc from `from` to `to`, closed by a straight chord back.
fn segment<'a>(
    spline: &'a Spline,
    from: [f64; 2],
    to: [f64; 2],
    clockwise: bool,
    backwards: bool,
) -> [Edge<'a>; 2] {
    [
        Edge {
            from,
            spline: Some(spline),
            clockwise,
            backwards,
        },
        line(to),
    ]
}

/// Parabola y = 2 - x*x/2, with x = 4t - 2.
fn parabola(reversed: bool) -> Spline {
    let mut ctrl = vec![[-2.0, 0.0], [0.0, 4.0], [2.0, 0.0]];
    if reversed {
        ctrl.reverse();
    }
    Spline {
        degree: 2,
        ctrl,
        mults: vec![3, 3],
        knots: vec![0.0, 1.0],
        weights: None,
    }
}

/// The closed rational circle of radius 2, counter-clockwise from its seam at angle 0.
fn circle() -> Spline {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    Spline {
        degree: 2,
        ctrl: [
            [2, 0],
            [2, 2],
            [0, 2],
            [-2, 2],
            [-2, 0],
            [-2, -2],
            [0, -2],
            [2, -2],
            [2, 0],
        ]
        .map(|[x, y]| [f64::from(x), f64::from(y)])
        .to_vec(),
        mults: vec![3, 2, 2, 2, 3],
        knots: vec![0.0, 0.25, 0.5, 0.75, 1.0],
        weights: Some(vec![1.0, w, 1.0, w, 1.0, w, 1.0, w, 1.0]),
    }
}

fn on_circle(degrees: f64) -> [f64; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    [2.0 * c, 2.0 * s]
}

#[test]
fn trimmed_open_spline_edge_stops_at_its_vertices() {
    // Area between x = -1 and 1 below the parabola. The profile runs from x = 1 to x = -1.
    let area = 4.0 - 1.0 / 3.0;
    for clockwise in [false, true] {
        let arc = parabola(!clockwise);
        for backwards in [false, true] {
            let solid = prism(&[
                Edge {
                    from: [1.0, 1.5],
                    spline: Some(&arc),
                    clockwise,
                    backwards,
                },
                line([-1.0, 1.5]),
                line([-1.0, 0.0]),
                line([1.0, 0.0]),
            ]);
            let label = format!("clockwise={clockwise} backwards={backwards}");
            assert_solid(&label, &solid, area);
        }
    }
}

#[test]
fn trimmed_rational_edge_and_seam_crossing() {
    let segment_area = |degrees: f64| {
        let a = degrees.to_radians();
        2.0 * (a - a.sin())
    };
    // Inside one turn, across the seam, and nearly all the way round through the seam.
    for (from, to, sweep) in [
        (30.0, 150.0, 120.0),
        (-60.0, 60.0, 120.0),
        (150.0, 30.0, 240.0),
    ] {
        for clockwise in [false, true] {
            let mut arc = circle();
            if clockwise {
                arc.ctrl.reverse();
            }
            for backwards in [false, true] {
                let ends = (on_circle(from), on_circle(to));
                let solid = prism(&segment(&arc, ends.0, ends.1, clockwise, backwards));
                let label = format!("{from}..{to} clockwise={clockwise} backwards={backwards}");
                assert_solid(&label, &solid, segment_area(sweep));
            }
        }
    }
}

#[test]
fn closed_spline_edge_starts_at_its_vertex() {
    for clockwise in [false, true] {
        let mut arc = circle();
        if clockwise {
            arc.ctrl.reverse();
        }
        for angle in [0.0, 103.0] {
            for backwards in [false, true] {
                let solid = prism(&[Edge {
                    from: on_circle(angle),
                    spline: Some(&arc),
                    clockwise,
                    backwards,
                }]);
                let label = format!("ring at {angle} clockwise={clockwise} backwards={backwards}");
                assert_solid(&label, &solid, 4.0 * std::f64::consts::PI);
                assert!(has_vertex(&solid, on_circle(angle)), "{label}");
            }
        }
    }
}

#[test]
fn spline_passing_its_vertex_twice() {
    // The edge is (1,0) (1,2) (-1,2) (-1,0); the polyline runs on and passes (1,0) again,
    // exactly in the first case and 5e-5 away in the second.
    for again in [1.0, 1.000_05] {
        let wire = Spline {
            degree: 1,
            ctrl: vec![
                [1.0, -0.5],
                [1.0, 2.0],
                [-1.0, 2.0],
                [-1.0, -1.0],
                [again, -1.0],
                [again, 0.5],
            ],
            mults: vec![2, 1, 1, 1, 1, 2],
            knots: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0],
            weights: None,
        };
        let solid = prism(&segment(&wire, [1.0, 0.0], [-1.0, 0.0], false, false));
        assert_solid(&format!("second pass at x={again}"), &solid, 4.0);
    }
}

#[test]
fn vertices_off_the_spline_keep_the_whole_curve() {
    let arc = parabola(true);
    let solid = prism(&segment(&arc, [2.0, 0.1], [-2.0, 0.1], false, false));
    assert!(has_vertex(&solid, [2.0, 0.0]) && has_vertex(&solid, [-2.0, 0.0]));
}
