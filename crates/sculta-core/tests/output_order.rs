//! Repeated calls with the same input must return the same ordered buffers (#924).
//! Every `HashMap` instance gets its own random seed, so repeating in-process exposes it.

use sculta_core::math::Vec3;
use sculta_core::mesh::PolyMesh;
use sculta_core::hull::convex_hull;

fn assert_stable<T: PartialEq + std::fmt::Debug>(run: impl Fn() -> T) {
    let first = run();
    for _ in 0..32 {
        assert_eq!(run(), first);
    }
}

fn buffers(m: &PolyMesh) -> (Vec<[u64; 3]>, Vec<Vec<usize>>) {
    (
        m.verts.iter().map(|v| [v.x, v.y, v.z].map(f64::to_bits)).collect(),
        m.faces.iter().map(|f| f.verts.to_vec()).collect(),
    )
}

#[test]
fn convex_hull_buffers_are_stable() {
    let points = [
        (0., 0., 0.), (2., 0., 0.), (0., 2., 0.), (0., 0., 2.),
        (2., 2., 0.), (2., 0., 2.), (0., 2., 2.), (2., 2., 2.), (0.2, 0.2, 0.2),
    ]
    .map(|(x, y, z)| Vec3::new(x, y, z));
    let mut cloud = PolyMesh::new();
    for p in points {
        cloud.add_vert(p);
    }
    assert_stable(|| buffers(&convex_hull(&cloud, 1).unwrap()));
}
