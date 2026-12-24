//! `compute_iso_fit` limits must match the published ISO 286-2 tables (micrometres).

use sculta_cad::compute_iso_fit;

#[test]
fn fit_limits_match_iso_286_tables() {
    let cases = [
        (4.0, "H6", "h6", (0.0, 8.0), (-8.0, 0.0)),
        (4.0, "H7", "g6", (0.0, 12.0), (-12.0, -4.0)),
        (20.0, "H11", "h11", (0.0, 130.0), (-130.0, 0.0)),
        (20.0, "K7", "h6", (-15.0, 6.0), (-13.0, 0.0)),
        (20.0, "H8", "k8", (0.0, 33.0), (0.0, 33.0)),
        (65.0, "H7", "s6", (0.0, 30.0), (53.0, 72.0)),
        (80.0, "H7", "s6", (0.0, 30.0), (59.0, 78.0)),
        (3.0, "H7", "k6", (0.0, 10.0), (0.0, 6.0)),
        (2.0, "H7", "g6", (0.0, 10.0), (-8.0, -2.0)),
    ];
    for (d, h, s, hole, shaft) in cases {
        let fit = compute_iso_fit(d, h, s).expect("fit");
        assert_eq!((fit.hole.lower_um, fit.hole.upper_um), hole, "{d} {h}");
        assert_eq!((fit.shaft.lower_um, fit.shaft.upper_um), shaft, "{d} {s}");
    }
}
