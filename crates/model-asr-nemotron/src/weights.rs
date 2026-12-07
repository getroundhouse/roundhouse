//! The prediction and joint networks' weights, as the Rust transducer runs them, whichever files they're read from.

#[cfg(any(target_os = "macos", target_os = "ios", test))]
use std::path::Path;

#[cfg(any(target_os = "macos", target_os = "ios", test))]
use crate::EngineError;

/// Each matrix is row-major, a row for each output, as `crate::linear::linear_rows` takes it.
#[derive(Debug, PartialEq)]
pub(crate) struct Weights {
    /// A row of `HIDDEN` for each token.
    pub(crate) embed: Vec<f32>,
    pub(crate) layers: [LstmLayer; 2],
    pub(crate) enc_weight: Vec<f32>,
    pub(crate) enc_bias: Vec<f32>,
    pub(crate) pred_weight: Vec<f32>,
    pub(crate) pred_bias: Vec<f32>,
    pub(crate) out_weight: Vec<f32>,
    pub(crate) out_bias: Vec<f32>,
}

/// Its four gates are in Core ML's order, `[input, forget, output, cell]`, a block of `HIDDEN` rows each.
#[derive(Debug, PartialEq)]
pub(crate) struct LstmLayer {
    pub(crate) weight_ih: Vec<f32>,
    pub(crate) weight_hh: Vec<f32>,
    /// The input's and the hidden state's biases, added.
    pub(crate) bias: Vec<f32>,
}

impl Weights {
    /// From the `fp16` weights in the Core ML export's decoder and joint, in `dir`.
    #[cfg(any(target_os = "macos", target_os = "ios", test))]
    pub(crate) fn from_core_ml(dir: &Path) -> Result<Self, EngineError> {
        use crate::blob::MlModelWeights;
        use crate::layout::{DECODER, JOINT};
        use crate::transducer::{ENCODED, GATES, HIDDEN, VOCAB_SIZE};

        let decoder = MlModelWeights::read(&dir.join(DECODER))?;
        let layer = |input: &str, hidden: &str, bias: &str| -> Result<LstmLayer, EngineError> {
            Ok(LstmLayer {
                weight_ih: decoder.tensor(input, GATES * HIDDEN)?,
                weight_hh: decoder.tensor(hidden, GATES * HIDDEN)?,
                bias: decoder.tensor(bias, GATES)?,
            })
        };
        let layers = [
            layer("concat_1_to_fp16", "concat_2_to_fp16", "concat_0_to_fp16")?,
            layer("concat_4_to_fp16", "concat_5_to_fp16", "concat_3_to_fp16")?,
        ];
        let joint = MlModelWeights::read(&dir.join(JOINT))?;
        Ok(Self {
            embed: decoder.tensor("module_prediction_embed_weight_to_fp16", VOCAB_SIZE * HIDDEN)?,
            layers,
            enc_weight: joint.tensor("joint_module_enc_weight_to_fp16", HIDDEN * ENCODED)?,
            enc_bias: joint.tensor("joint_module_enc_bias_to_fp16", HIDDEN)?,
            pred_weight: joint.tensor("joint_module_pred_weight_to_fp16", HIDDEN * HIDDEN)?,
            pred_bias: joint.tensor("joint_module_pred_bias_to_fp16", HIDDEN)?,
            out_weight: joint.tensor("joint_module_joint_net_2_weight_to_fp16", VOCAB_SIZE * HIDDEN)?,
            out_bias: joint.tensor("joint_module_joint_net_2_bias_to_fp16", VOCAB_SIZE)?,
        })
    }
}

/// Weights written as Core ML's export holds them, for tests of what reads them.
#[cfg(test)]
pub(crate) mod testing {
    use std::fmt::Write as _;
    use std::path::Path;

    use super::{LstmLayer, Weights};
    use crate::blob::{MODEL_MIL, WEIGHT_BIN};
    use crate::layout::{DECODER, JOINT};
    use crate::transducer::{ENCODED, GATES, HIDDEN, VOCAB_SIZE};

    /// Weights whose values vary, so a value read from the wrong place shows, each a normal `fp16` that halves
    /// exactly.
    pub(crate) fn varied() -> Weights {
        let mut next = 0_u32;
        let mut values = |count: usize| -> Vec<f32> {
            (0..count)
                .map(|_| {
                    next += 1;
                    // Exponents from 2^-9 to 2^5, and every mantissa, with either sign.
                    let bits = (next % 0x3c00 + 0x1800) | ((next & 1) << 15);
                    f32::from_bits(((bits & 0x8000) << 16) | (((bits >> 10) & 0x1f) + 112) << 23 | (bits & 0x3ff) << 13)
                })
                .collect()
        };
        let mut layer =
            || LstmLayer { weight_ih: values(GATES * HIDDEN), weight_hh: values(GATES * HIDDEN), bias: values(GATES) };
        let layers = [layer(), layer()];
        Weights {
            embed: values(VOCAB_SIZE * HIDDEN),
            layers,
            enc_weight: values(HIDDEN * ENCODED),
            enc_bias: values(HIDDEN),
            pred_weight: values(HIDDEN * HIDDEN),
            pred_bias: values(HIDDEN),
            out_weight: values(VOCAB_SIZE * HIDDEN),
            out_bias: values(VOCAB_SIZE),
        }
    }

    /// `weights` as the Core ML export holds them in `dir`, in `fp16`, which each value has to fit exactly.
    pub(crate) fn write_core_ml(dir: &Path, weights: &Weights) {
        let [layer0, layer1] = &weights.layers;
        write_bundle(
            &dir.join(DECODER),
            &[
                ("module_prediction_embed_weight_to_fp16", &weights.embed),
                ("concat_1_to_fp16", &layer0.weight_ih),
                ("concat_2_to_fp16", &layer0.weight_hh),
                ("concat_0_to_fp16", &layer0.bias),
                ("concat_4_to_fp16", &layer1.weight_ih),
                ("concat_5_to_fp16", &layer1.weight_hh),
                ("concat_3_to_fp16", &layer1.bias),
            ],
        );
        write_bundle(
            &dir.join(JOINT),
            &[
                ("joint_module_enc_weight_to_fp16", &weights.enc_weight),
                ("joint_module_enc_bias_to_fp16", &weights.enc_bias),
                ("joint_module_pred_weight_to_fp16", &weights.pred_weight),
                ("joint_module_pred_bias_to_fp16", &weights.pred_bias),
                ("joint_module_joint_net_2_weight_to_fp16", &weights.out_weight),
                ("joint_module_joint_net_2_bias_to_fp16", &weights.out_bias),
            ],
        );
    }

    fn write_bundle(dir: &Path, tensors: &[(&str, &[f32])]) {
        std::fs::create_dir_all(dir.join("weights")).unwrap();
        let mut mil = String::new();
        let mut bin = vec![0u8; 64];
        for &(name, values) in tensors {
            let (offset, count) = (bin.len(), values.len());
            let _ = writeln!(
                mil,
                "tensor<fp16, [{count}]> {name} = const()[val = tensor<fp16, [{count}]>(BLOBFILE(path = tensor<string, []>(\"@model_path/weights/weight.bin\"), offset = tensor<uint64, []>({offset})))];"
            );
            let mut header = [0u8; 64];
            header[..4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
            header[4..8].copy_from_slice(&1u32.to_le_bytes());
            header[8..16].copy_from_slice(&u64::try_from(count * 2).unwrap().to_le_bytes());
            header[16..24].copy_from_slice(&u64::try_from(offset + 64).unwrap().to_le_bytes());
            bin.extend_from_slice(&header);
            for &value in values {
                bin.extend_from_slice(&f16_bits(value).to_le_bytes());
            }
            let pad = (64 - (bin.len() % 64)) % 64;
            bin.resize(bin.len() + pad, 0);
        }
        std::fs::write(dir.join(MODEL_MIL), mil).unwrap();
        std::fs::write(dir.join(WEIGHT_BIN), bin).unwrap();
    }

    /// The `fp16` that's exactly `value`, which has to be zero or a normal `fp16`.
    fn f16_bits(value: f32) -> u16 {
        if value == 0.0 {
            return 0;
        }
        let bits = value.to_bits();
        let exponent = ((bits >> 23) & 0xff) - 112;
        assert!((1..31).contains(&exponent) && bits.trailing_zeros() >= 13, "{value} isn't a normal fp16");
        u16::try_from(((bits >> 16) & 0x8000) | (exponent << 10) | ((bits >> 13) & 0x3ff)).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::Weights;
    use super::testing::{varied, write_core_ml};

    #[test]
    fn core_mls_files_give_the_weights_written_into_them() {
        let weights = varied();
        let dir = tempfile::tempdir().unwrap();
        write_core_ml(dir.path(), &weights);

        assert_eq!(Weights::from_core_ml(dir.path()).unwrap(), weights);
        std::fs::remove_file(dir.path().join(crate::layout::JOINT).join(crate::blob::WEIGHT_BIN)).unwrap();
        assert!(Weights::from_core_ml(dir.path()).is_err(), "the joint's weights are gone");
    }
}
