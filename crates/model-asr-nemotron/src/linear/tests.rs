use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::portable;

/// A layer of `rows` inputs, its weights and its biases, with inputs shorter than, as long as, and several times as
/// long as the lanes the portable layer sums in, with and without some left over.
fn layer() -> impl Strategy<Value = (usize, Vec<f32>, Vec<f32>, Vec<f32>)> {
    (0..5_usize, 1..6_usize, 1..70_usize).prop_flat_map(|(rows, out_dim, in_dim)| {
        let values = |n| prop::collection::vec(-2.0_f32..2.0, n);
        (Just(rows), values(rows * in_dim), values(out_dim * in_dim), values(out_dim))
    })
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    #[test]
    fn the_portable_layer_is_within_rounding_of_the_layer_summed_in_double_precision(
        (rows, x, weight, bias) in layer()
    ) {
        let (out_dim, in_dim) = (bias.len(), weight.len() / bias.len());
        let mut out = vec![0.0_f32; rows * out_dim];

        portable::linear_rows(&x, rows, &weight, &bias, &mut out);

        for (r, x_row) in x.chunks_exact(in_dim).enumerate() {
            for (o, w_row) in weight.chunks_exact(in_dim).enumerate() {
                let terms = x_row.iter().zip(w_row).map(|(&xv, &wv)| f64::from(xv) * f64::from(wv));
                let (exact, size) = terms.fold((f64::from(bias[o]), f64::from(bias[o].abs())), |(sum, size), term| {
                    (sum + term, size + term.abs())
                });
                let got = f64::from(out[r * out_dim + o]);
                prop_assert!((got - exact).abs() <= 1e-5 * size + 1e-6, "row {r}, output {o}: {got} against {exact}");
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[test]
fn accelerate_and_portable_agree_across_multiple_rows() {
    let x = [0.5_f32, -1.25, 2.0, 0.75, -0.5, 1.5];
    let weight = [
        1.0_f32, 0.5, -0.25, // out 0
        -2.0, 1.5, 0.75, // out 1
        0.25, -0.5, 1.25, // out 2
        3.0, -1.0, 0.5, // out 3
    ];
    let bias = [0.1_f32, -0.2, 0.3, -0.4];
    let mut accel = [0.0_f32; 8];
    let mut rust = [0.0_f32; 8];

    super::accelerate::linear_rows(&x, 2, &weight, &bias, &mut accel);
    portable::linear_rows(&x, 2, &weight, &bias, &mut rust);

    for (a, b) in accel.iter().zip(rust.iter()) {
        assert!((a - b).abs() < 1e-5, "{accel:?} vs {rust:?}");
    }
}
