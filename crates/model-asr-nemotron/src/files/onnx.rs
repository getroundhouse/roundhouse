//! Our export of NVIDIA's model, made by `tools/nemotron-export`, which Windows and Linux run with ONNX Runtime. The
//! paths are the export's, as its contract names them.

use models::{ModelFile, ModelFiles};

pub(crate) const WEIGHTS: &str = "transducer.safetensors";
pub(crate) const VOCABULARY: &str = "vocab.json";

/// The precision of the export's encoder, each in a separate file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// Each matrix multiply in 8 bits.
    Int8,
    Fp16,
    Fp32,
}

impl Precision {
    /// The only one the app downloads, since it's the fastest on a CPU, as
    /// `docs/decisions/dictation-encoder-on-the-cpu.md` says. The speech eval times the others in an export's folder.
    pub const DOWNLOADED: Self = Self::Int8;

    #[cfg(any(test, feature = "testing"))]
    const ALL: [Self; 3] = [Self::Int8, Self::Fp16, Self::Fp32];

    pub(crate) const fn file(self) -> &'static str {
        match self {
            Self::Int8 => "onnx/encoder-int8.onnx",
            Self::Fp16 => "onnx/encoder-fp16.onnx",
            Self::Fp32 => "onnx/encoder-fp32.onnx",
        }
    }

    /// As the export names its file.
    #[cfg(any(test, feature = "testing"))]
    const fn name(self) -> &'static str {
        match self {
            Self::Int8 => "int8",
            Self::Fp16 => "fp16",
            Self::Fp32 => "fp32",
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl std::fmt::Display for Precision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(any(test, feature = "testing"))]
impl std::str::FromStr for Precision {
    type Err = crate::EngineError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|precision| precision.name() == name)
            .ok_or_else(|| crate::EngineError(format!("no encoder is {name}, only int8, fp16 and fp32")))
    }
}

pub(crate) const MODEL: ModelFiles = ModelFiles {
    repository: "getroundhouse/nemotron-labs-unified-asr-0.6b",
    revision: "e0fc99c318559f43f876dc833432a0e729250f4d",
    files: &[
        ModelFile::new(
            Precision::DOWNLOADED.file(),
            661_756_210,
            "bc4cbf456e1afd95362303a18a1636d3759c66063190dc10b551e62f5ff574ed",
        ),
        ModelFile::new(WEIGHTS, 25_755_664, "1f262bac3b0e7cbfc27ab651116bcde74ae1cf2d4634810d3c8c48d4f549e667"),
        ModelFile::new(VOCABULARY, 67_489, "09ae4e49089dd601216ec052dd8bbd474a3709db6e332478ce6a54e47da2ad22"),
    ],
};

#[cfg(test)]
mod tests {
    use super::{MODEL, Precision};

    #[test]
    fn the_onnx_export_is_0_7_gb() {
        assert_eq!((MODEL.size_bytes() + 50_000_000) / 100_000_000, 7);
    }

    #[test]
    fn a_precision_is_named_as_its_file_is() {
        for precision in Precision::ALL {
            let name = precision.to_string();

            assert_eq!(name.parse::<Precision>().unwrap(), precision);
            assert_eq!(precision.file(), format!("onnx/encoder-{name}.onnx"));
        }
        assert!("int4".parse::<Precision>().is_err());
    }
}
