//! Our export's files that Apple's systems run with Core ML, on the Neural Engine.

use models::{ModelFile, ModelFiles};

use super::{REPOSITORY, REVISION, TRANSDUCER, VOCABULARY};

/// The 8-bit encoder, compiled, with a function for each window, which share its weights.
#[cfg(any(target_os = "macos", target_os = "ios", test))]
pub(crate) const ENCODER: &str = "coreml/encoder-int8.mlmodelc";
/// The function for [`crate::Window::CORE_ML`].
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) const LIVE_FUNCTION: &str = "live_70_2_5";
/// The function for a piece of `crate::engine::LONGEST`.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) const OFFLINE_FUNCTION: &str = "offline_15s";

pub(crate) const MODEL: ModelFiles = ModelFiles { repository: REPOSITORY, revision: REVISION, files: FILES };

const FILES: &[ModelFile] = &[
    ModelFile::new(
        "coreml/encoder-int8.mlmodelc/analytics/coremldata.bin",
        243,
        "ac71671a00790e5f9f0809b872870d64e0bedb686e429c631d8c609259973fe3",
    ),
    ModelFile::new(
        "coreml/encoder-int8.mlmodelc/coremldata.bin",
        417,
        "2c9eb6ba55cc3943ef786b4d7566af7090111dc0a6961e20f8d8efc6c764829e",
    ),
    ModelFile::new(
        "coreml/encoder-int8.mlmodelc/model.mil",
        2_080_549,
        "f2287c1da2ce501bd66c086e51b219a6ea44a7c586b2c00f5950453c5a8d177d",
    ),
    ModelFile::new(
        "coreml/encoder-int8.mlmodelc/weights/weight.bin",
        603_349_486,
        "2edd52a2fe5c0bb2011fedc49ce8c0a72351f11b2691aab0bfcf40d273a6ffcb",
    ),
    TRANSDUCER,
    VOCABULARY,
];

#[cfg(test)]
mod tests {
    use super::{ENCODER, FILES, MODEL};
    use crate::files::{TRANSDUCER, VOCABULARY};

    #[test]
    fn everything_the_engine_loads_is_listed() {
        let prefix = format!("{ENCODER}/");
        assert!(FILES.iter().any(|file| file.path.starts_with(&prefix)), "{ENCODER} isn't in FILES");
        for path in [TRANSDUCER.path, VOCABULARY.path] {
            assert!(FILES.iter().any(|file| file.path == path), "{path} isn't in FILES");
        }
    }

    #[test]
    fn the_core_ml_export_is_0_6_gb() {
        assert_eq!((MODEL.size_bytes() + 50_000_000) / 100_000_000, 6);
    }
}
