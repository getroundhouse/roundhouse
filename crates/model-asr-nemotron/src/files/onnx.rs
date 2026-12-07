//! Our export of NVIDIA's model, made by `tools/nemotron-export`, which Windows and Linux run with ONNX Runtime. The
//! paths are the export's, as its contract names them.

use models::{ModelFile, ModelFiles};

/// The export's 8-bit encoder, the fastest on a CPU, as `docs/decisions/dictation-encoder-on-the-cpu.md` says.
pub(crate) const ENCODER: &str = "onnx/encoder-int8.onnx";
pub(crate) const WEIGHTS: &str = "transducer.safetensors";
pub(crate) const VOCABULARY: &str = "vocab.json";

pub(crate) const MODEL: ModelFiles = ModelFiles {
    repository: "getroundhouse/nemotron-labs-unified-asr-0.6b",
    revision: "e0fc99c318559f43f876dc833432a0e729250f4d",
    files: &[
        ModelFile::new(ENCODER, 661_756_210, "bc4cbf456e1afd95362303a18a1636d3759c66063190dc10b551e62f5ff574ed"),
        ModelFile::new(WEIGHTS, 25_755_664, "1f262bac3b0e7cbfc27ab651116bcde74ae1cf2d4634810d3c8c48d4f549e667"),
        ModelFile::new(VOCABULARY, 67_489, "09ae4e49089dd601216ec052dd8bbd474a3709db6e332478ce6a54e47da2ad22"),
    ],
};

#[cfg(test)]
mod tests {
    use super::MODEL;

    #[test]
    fn the_onnx_export_is_0_7_gb() {
        assert_eq!((MODEL.size_bytes() + 50_000_000) / 100_000_000, 7);
    }
}
