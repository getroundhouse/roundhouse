//! Portable row-major `out = x * weight^T + bias` for platforms without Accelerate, and to check Accelerate against.

/// How many sums a dot product keeps apart. With one, each addition waits for the last, so the compiler can't put
/// them in a vector register on any target. 16 fill four of SSE2's, x86-64's baseline, or NEON's.
const LANES: usize = 16;

pub(crate) fn linear_rows(x: &[f32], rows: usize, weight: &[f32], bias: &[f32], out: &mut [f32]) {
    let out_dim = bias.len();
    if rows == 0 || out_dim == 0 {
        return;
    }
    let in_dim = weight.len() / out_dim;
    assert_eq!(weight.len(), out_dim * in_dim);
    assert_eq!(x.len(), rows * in_dim);
    assert_eq!(out.len(), rows * out_dim);
    for (x_row, out_row) in x.chunks_exact(in_dim).zip(out.chunks_exact_mut(out_dim)) {
        for ((dest, &b), w_row) in out_row.iter_mut().zip(bias.iter()).zip(weight.chunks_exact(in_dim)) {
            *dest = b + dot(x_row, w_row);
        }
    }
}

fn dot(x: &[f32], w: &[f32]) -> f32 {
    let (x_lanes, x_rest) = x.as_chunks::<LANES>();
    let (w_lanes, w_rest) = w.as_chunks::<LANES>();
    let mut sums = [0.0_f32; LANES];
    for (xs, ws) in x_lanes.iter().zip(w_lanes) {
        for ((sum, &xv), &wv) in sums.iter_mut().zip(xs).zip(ws) {
            *sum += xv * wv;
        }
    }
    let rest: f32 = x_rest.iter().zip(w_rest).map(|(&xv, &wv)| xv * wv).sum();
    sums.iter().sum::<f32>() + rest
}
