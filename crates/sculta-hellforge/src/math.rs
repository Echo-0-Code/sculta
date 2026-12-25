//! Row-major 4x4 matrices for joint transforms.

pub type Mat4 = [[f64; 4]; 4];

pub const IDENTITY: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Translation, rotation quaternion (x, y, z, w) and scale of a glTF node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trs {
    pub t: [f64; 3],
    pub r: [f64; 4],
    pub s: [f64; 3],
}

impl Trs {
    pub const IDENTITY: Self = Self { t: [0.0; 3], r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] };

    pub fn matrix(&self) -> Mat4 {
        let len = self.r.iter().map(|v| v * v).sum::<f64>().sqrt();
        let [x, y, z, w] = self.r.map(|v| v / len);
        let turn = [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
            [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
            [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
        ];
        let mut m = IDENTITY;
        for (row, (turn, t)) in m.iter_mut().zip(turn.iter().zip(self.t)) {
            *row = [turn[0] * self.s[0], turn[1] * self.s[1], turn[2] * self.s[2], t];
        }
        m
    }

    /// `None` if `m` is sheared, which a glTF node cannot say.
    pub fn from_matrix(m: &Mat4) -> Option<Self> {
        let mut s = [0, 1, 2].map(|c| dot(column(m, c), column(m, c)).sqrt());
        if determinant(m) < 0.0 {
            s[0] = -s[0];
        }
        let e = |r: usize, c: usize| m[r][c] / s[c];
        // Shepperd's method: divide by the largest of the four components.
        let (a, b, c) = (e(0, 0), e(1, 1), e(2, 2));
        let r = if a + b + c > 0.0 {
            [e(2, 1) - e(1, 2), e(0, 2) - e(2, 0), e(1, 0) - e(0, 1), 1.0 + a + b + c]
        } else if a >= b && a >= c {
            [1.0 + a - b - c, e(0, 1) + e(1, 0), e(0, 2) + e(2, 0), e(2, 1) - e(1, 2)]
        } else if b >= c {
            [e(0, 1) + e(1, 0), 1.0 - a + b - c, e(1, 2) + e(2, 1), e(0, 2) - e(2, 0)]
        } else {
            [e(0, 2) + e(2, 0), e(1, 2) + e(2, 1), 1.0 - a - b + c, e(1, 0) - e(0, 1)]
        };
        let len = r.iter().map(|v| v * v).sum::<f64>().sqrt();
        let out = Self { t: [m[0][3], m[1][3], m[2][3]], r: r.map(|v| v / len), s };
        let back = out.matrix();
        let same = back.iter().flatten().zip(m.iter().flatten()).all(|(a, b)| (a - b).abs() <= 1e-6 * (1.0 + b.abs()));
        same.then_some(out)
    }
}

pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|i| a[r][i] * b[i][c]).sum()))
}

/// Inverse of a transform; `None` if it flattens space.
pub fn inverse(m: &Mat4) -> Option<Mat4> {
    let det = determinant(m);
    if !det.is_finite() || det.abs() < 1e-30 {
        return None;
    }
    let (a, b, c) = (column(m, 0), column(m, 1), column(m, 2));
    let rows = [cross(b, c), cross(c, a), cross(a, b)].map(|r| r.map(|v| v / det));
    let t = [m[0][3], m[1][3], m[2][3]];
    let mut out = IDENTITY;
    for (to, r) in out.iter_mut().zip(rows) {
        *to = [r[0], r[1], r[2], -dot(r, t)];
    }
    Some(out)
}

pub fn apply(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| dot([m[r][0], m[r][1], m[r][2]], p) + m[r][3])
}

pub fn determinant(m: &Mat4) -> f64 {
    dot(column(m, 0), cross(column(m, 1), column(m, 2)))
}

pub fn column(m: &Mat4, c: usize) -> [f64; 3] {
    [m[0][c], m[1][c], m[2][c]]
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}
