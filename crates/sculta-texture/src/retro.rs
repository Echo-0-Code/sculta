//! Small textures in few colours, for the look of old consoles.

const COLOURS: usize = 16;

/// Average `px` (`from.0` by `from.1`) down to `to`, and keep the 16 colours that suit it best.
pub fn shrink(px: &[[f32; 4]], from: (usize, usize), to: (usize, usize)) -> Vec<[f32; 4]> {
    let span = |i: usize, small: usize, large: usize| {
        let start = i * large / small;
        start..((i + 1) * large / small).max(start + 1)
    };
    let mut out = Vec::with_capacity(to.0 * to.1);
    for y in 0..to.1 {
        for x in 0..to.0 {
            let (mut sum, mut n) = ([0.0f32; 4], 0.0f32);
            for row in span(y, to.1, from.1) {
                for p in span(x, to.0, from.0).filter_map(|col| px.get(row * from.0 + col)) {
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += v;
                    }
                    n += 1.0;
                }
            }
            out.push(sum.map(|s| s / n.max(1.0)));
        }
    }
    limit_colours(&mut out);
    out
}

/// Median cut: split the group with the widest channel at its middle until there are enough.
fn limit_colours(px: &mut [[f32; 4]]) {
    let widest = |group: &[usize], px: &[[f32; 4]]| {
        (0..3)
            .map(|c| {
                let values = group.iter().map(|&i| px[i][c]);
                (values.clone().fold(f32::MIN, f32::max) - values.fold(f32::MAX, f32::min), c)
            })
            .fold((-1.0, 0), |a, b| if b.0 > a.0 { b } else { a })
    };
    let mut groups = vec![(0..px.len()).collect::<Vec<_>>()];
    while groups.len() < COLOURS {
        let widths = groups.iter().enumerate().map(|(g, group)| (widest(group, px), g));
        let ((width, c), g) = widths.fold(((0.0, 0), 0), |a, b| if b.0 .0 > a.0 .0 { b } else { a });
        if width < 1.0 / 255.0 {
            break;
        }
        // Ties are broken by position, so the result never depends on the sort.
        groups[g].sort_unstable_by(|&a, &b| px[a][c].total_cmp(&px[b][c]).then(a.cmp(&b)));
        let half = groups[g].len() / 2;
        let upper = groups[g].split_off(half);
        groups.push(upper);
    }
    for group in groups {
        let mean = [0, 1, 2].map(|c| group.iter().map(|&i| px[i][c]).sum::<f32>() / group.len() as f32);
        for i in group {
            px[i] = [mean[0], mean[1], mean[2], if px[i][3] < 0.5 { 0.0 } else { 1.0 }];
        }
    }
}
