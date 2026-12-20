//! A made-up model as big as the real one, empty, for a picture of how dictation stands that says the real model's
//! size. Only a download that finishes checks a file's hash. It's loaded as [`crate::fake::FakeEngine`].

use std::path::Path;

use models::{ModelFile, ModelFiles};

const HALF_BYTES: u64 = model_asr_nemotron::MODEL.size_bytes() / 2;

pub const HALF: ModelFile = ModelFile { path: "coreml/vocab.json", size_bytes: HALF_BYTES, sha256: [0; 32] };

pub const OTHER_HALF: ModelFile =
    ModelFile { path: "coreml/encoder.mlmodelc/weights/weight.bin", size_bytes: HALF_BYTES, sha256: [0; 32] };

pub const MODEL: ModelFiles = ModelFiles { repository: "test", revision: "made-up", files: &[HALF, OTHER_HALF] };
/// Each as big as it says it is, and sparse, so it takes no room.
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
