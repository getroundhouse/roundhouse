//! A made-up model as big as the real one, empty, which only its files' sizes say is there, for a picture of how
//! dictation stands that says the real model's size. Only a download that finishes checks a file's hash, which none
//! does with it. It's loaded as [`crate::fake::FakeEngine`].

use std::path::Path;

use models::{ModelFile, ModelFiles};

const HALF_BYTES: u64 = crate::nemotron::MODEL.size_bytes() / 2;

/// Half of it.
pub const HALF: ModelFile = ModelFile { path: "coreml/vocab.json", size_bytes: HALF_BYTES, sha256: [0; 32] };

/// The other half.
pub const OTHER_HALF: ModelFile =
    ModelFile { path: "coreml/encoder.mlmodelc/weights/weight.bin", size_bytes: HALF_BYTES, sha256: [0; 32] };

/// Both halves.
pub const MODEL: ModelFiles = ModelFiles { repository: "test", revision: "made-up", files: &[HALF, OTHER_HALF] };

/// Puts `files` of the model in `models`, each as big as it says it is, and sparse, so it takes no room.
///
/// # Errors
/// If one couldn't be made.
pub fn put(models: &Path, files: &[ModelFile]) -> std::io::Result<()> {
    for file in files {
        let at = MODEL.dir(models).join(file.path);
        if let Some(folder) = at.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::File::create(at)?.set_len(file.size_bytes)?;
    }
    Ok(())
}
