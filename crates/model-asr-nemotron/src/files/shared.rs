//! What every runtime downloads alike: the repository and revision, and the files they share, at the paths our export
//! writes them to, as its `CONTRACT.md` names them.

use models::ModelFile;

/// Our export of NVIDIA's model on Hugging Face, made by `tools/nemotron-export`.
pub(crate) const REPOSITORY: &str = "getroundhouse/nemotron-labs-unified-asr-0.6b";
/// One revision for every runtime, so the files they share are pinned once.
pub(crate) const REVISION: &str = "08660b0ffdabd11ab9a9042b8f307e36d79b5573";

/// Each token's piece.
pub(crate) const VOCABULARY: ModelFile =
    ModelFile::new("vocab.json", 67_489, "09ae4e49089dd601216ec052dd8bbd474a3709db6e332478ce6a54e47da2ad22");
/// The prediction and joint networks' weights.
pub(crate) const TRANSDUCER: ModelFile = ModelFile::new(
    "transducer.safetensors",
    25_755_664,
    "1f262bac3b0e7cbfc27ab651116bcde74ae1cf2d4634810d3c8c48d4f549e667",
);
