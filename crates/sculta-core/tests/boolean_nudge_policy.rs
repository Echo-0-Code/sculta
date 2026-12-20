use sculta_core::boolean::{
    boolean_batch, boolean_op, boolean_op_certified, boolean_op_owned_certified, with_tool_nudge_report, BoolOp,
    BOOLEAN_APPROXIMATE_CODE,
};
use sculta_core::math::Vec3;
use sculta_core::primitives::make_box;
use sculta_core::{PolyMesh, Scene};

fn fixtures() -> (PolyMesh, PolyMesh) {
    let a = make_box(2.0, 2.0, 2.0, 1);
    let mut b = make_box(1.0, 1.0, 1.0, 2);
    b.rotate_deg(0.0, 0.0, 1e-7);
    b.translate(Vec3::new(1.499999, 1.0, 1.5));
    (a, b)
}

#[test]
fn raw_owned_borrowed_batch_report_in_scope_and_keep_behaviour_outside() {
    let (a, b) = fixtures();
    let fp = (a.geometry_fingerprint(), b.geometry_fingerprint());
    // Unscoped library calls keep their behaviour (same geometry, no error); the scope adds the report.
    let raw = boolean_op(&a, &b, BoolOp::Union, None, 3).expect("unscoped call behaves as before");
    let (m, r) = with_tool_nudge_report(|| boolean_op(&a, &b, BoolOp::Union, None, 3)).expect("reported borrowed");
    assert!(!r.is_empty());
    assert_eq!(raw.geometry_fingerprint(), m.geometry_fingerprint());
    assert!(!format!("{r:?}").is_empty() && BOOLEAN_APPROXIMATE_CODE.starts_with("SCULTA_"));
    assert!((m.signed_volume().abs() - 9.0).abs() > 1e-9);
    let (_, r) = with_tool_nudge_report(|| boolean_op_certified(&a, None, &b, BoolOp::Union, None, 3))
        .expect("reported certified");
    assert!(!r.is_empty());
    let (_, r) = with_tool_nudge_report(|| boolean_op_owned_certified(a.clone(), None, &b, BoolOp::Union, None, 3))
        .expect("reported owned");
    assert!(!r.is_empty());
    boolean_batch(&a, std::slice::from_ref(&b), BoolOp::Union, None, 3).expect("unscoped batch behaves as before");
    let (_, r) = with_tool_nudge_report(|| boolean_batch(&a, std::slice::from_ref(&b), BoolOp::Union, None, 3))
        .expect("reported batch");
    assert!(!r.is_empty());
    assert_eq!((a.geometry_fingerprint(), b.geometry_fingerprint()), fp);
    let mut c = make_box(2.0, 2.0, 2.0, 2);
    c.translate(Vec3::new(1.0, 0.0, 0.0));
    let (exact, r) = with_tool_nudge_report(|| boolean_op(&a, &c, BoolOp::Union, None, 3)).expect("exact");
    assert!(r.is_empty());
    assert!((exact.signed_volume().abs() - 12.0).abs() < 1e-9);
}

#[test]
fn scene_direct_strict_does_not_replace_or_consume_operands() {
    let (a, b) = fixtures();
    for strict in [true, false] {
        let mut s = Scene::new();
        s.strict_manifold = strict;
        s.set_part("a", a.clone()).expect("a");
        s.set_part("b", b.clone()).expect("b");
        let rev = s.revision();
        let result = s.boolean_parts("a", "b", BoolOp::Union, false);
        if strict {
            assert!(result
                .expect_err("strict")
                .to_string()
                .contains(BOOLEAN_APPROXIMATE_CODE));
            assert_eq!(s.revision(), rev);
            assert_eq!(
                s.get_part("a").expect("a").geometry_fingerprint(),
                a.geometry_fingerprint()
            );
            assert_eq!(
                s.get_part("b").expect("b").geometry_fingerprint(),
                b.geometry_fingerprint()
            );
            assert!(!s.observe(0.0, None).boolean_approximate);
        } else {
            result.expect("permissive");
            assert!(s.get_part("b").is_err());
            assert!(s.observe(0.0, None).boolean_approximate);
        }
    }
}

/// #94: thin tubes that meet at one point (stays at a masthead) union exactly, without a
/// shifted tool, whether their ends meet or overlap.
#[test]
fn thin_tubes_meeting_at_a_point_union_without_a_shift() {
    use sculta_core::boolean::{boolean_batch, with_tool_nudge_report, BoolOp};
    use sculta_core::math::Vec3;
    use sculta_core::primitives::make_tube;
    let rnd = |i: u64| {
        let mut x = i.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51afd7ed558ccd);
        x ^= x >> 33;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let exact = |a: &sculta_core::PolyMesh, tools: &[sculta_core::PolyMesh]| {
        let (out, events) = with_tool_nudge_report(|| boolean_batch(a, tools, BoolOp::Union, None, 9)).unwrap();
        (out, events.iter().any(|e| e.kind.perturbs_result()))
    };
    // The dinghy: two shrouds and a forestay ending at the masthead, and the issue's example.
    let p = Vec3::new(0.0, 1.1, 4.2);
    let stays = [
        make_tube(&[p, Vec3::new(-0.78, 0.95, 0.4)], 0.004, 12, false, 1).unwrap(),
        make_tube(&[p, Vec3::new(0.78, 0.95, 0.4)], 0.004, 12, false, 2).unwrap(),
        make_tube(&[Vec3::new(0.0, 2.05, 0.55), p], 0.004, 12, false, 3).unwrap(),
    ];
    let (out, shifted) = exact(&stays[0], &stays[1..]);
    assert!(!shifted, "dinghy stays needed a shifted tool");
    let inv = sculta_core::MeshInvariants::compute(&out);
    assert!(inv.watertight && inv.non_manifold_edges == 0, "dinghy stays: {inv:?}");
    let top = Vec3::new(0.0, 0.0, 4.0);
    let issue = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)]
        .map(|end| make_tube(&[top, end], 0.004, 12, false, 4).unwrap());
    assert!(!exact(&issue[0], &issue[1..]).1, "issue #94 example needed a shifted tool");

    // Random pairs from one point, ends meeting or passing it by half a radius.
    let mut shifted = Vec::new();
    for k in 0..60u64 {
        let p = Vec3::new(rnd(k * 7) * 2.0 - 1.0, rnd(k * 7 + 1) * 2.0 - 1.0, 3.0 + rnd(k * 7 + 2));
        let dir = |s: u64| Vec3::new(rnd(s) * 2.0 - 1.0, rnd(s + 1) * 2.0 - 1.0, -rnd(s + 2) - 0.2);
        let (da, db) = (dir(k * 7 + 3), dir(k * 7 + 5));
        let past = if k % 2 == 0 { 0.0 } else { 0.002 };
        let a = make_tube(&[p - da.normalized() * past, p + da * 3.0], 0.004, 12, false, 1).unwrap();
        let b = make_tube(&[p + db * 3.0, p - db.normalized() * past], 0.004, 12, false, 2).unwrap();
        if exact(&a, std::slice::from_ref(&b)).1 {
            shifted.push(k);
        }
    }
    assert!(shifted.is_empty(), "pairs needing a shifted tool: {shifted:?}");
}
