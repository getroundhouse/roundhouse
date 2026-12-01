//! The model's files: Fluid Inference's Core ML export of NVIDIA's model, at a revision of its Hugging Face repository
//! pinned so what's downloaded is what was measured. Only the files the engine loads: the 70/2/5 live encoder, the
//! offline encoder, the decoder, the joint that takes one step at a time, and the vocabulary. The encoders are the
//! repository's 8-bit ones, which take half the memory of its 16-bit ones, and half the download, so an iPhone has
//! room for them. They hear English as well, and the other languages measured with about 2 more errors in 1,000
//! words, as #3027 has it. The model is NVIDIA's,
//! under the OpenMDW-1.1 licence, which lets it be used, and passed on with the licence and its notices. The app
//! downloads them, as "Dictation" in `docs/spec/settings.md` says, rather than pass them on.

use models::{ModelFile, ModelFiles};

/// The files the engine loads.
pub const MODEL: ModelFiles = ModelFiles {
    repository: "FluidInference/nemotron-labs-unified-asr-0.6b-coreml",
    revision: "bd13ddde81d3134719c520845346b3252daf3175",
    files: FILES,
};

const FILES: &[ModelFile] = &[
    ModelFile::new(
        "coreml/nemotron_unified_decoder.mlmodelc/analytics/coremldata.bin",
        243,
        "93b62b4a28bf99a52f496dff2b25022d907ded1918936490ed83f0493edbd01b",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_decoder.mlmodelc/coremldata.bin",
        564,
        "9f5ae02afe1022a82c0cddbf3a48ceca947e9e34c33b28b3ce216dbe0b8297ad",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_decoder.mlmodelc/metadata.json",
        3_445,
        "70664a31626b36eda11becaa4b3b378efb7d368405b3eedb075cc4b5fa46f11e",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_decoder.mlmodelc/model.mil",
        13_106,
        "9c89bbd4cc33f55e3a04526e8f17e1dd6952fe2720c65bd61692dd4dec8a0349",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_decoder.mlmodelc/weights/weight.bin",
        18_360_832,
        "ba1e400896aa4ba2e6fa989322401c38948a0c82cbc94d54bc7d2324d4a1acab",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_int8.mlmodelc/analytics/coremldata.bin",
        243,
        "e75b4052ae9ce0583e50ac3a950325786027efba123fc8ef4c63e9ded7998fbf",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_int8.mlmodelc/coremldata.bin",
        538,
        "f8cf423d71c81409ac8596932ce1c70a29908481c30baf50637ecd829e0ccb0c",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_int8.mlmodelc/metadata.json",
        3_359,
        "853a0814adf4c2e96d2a8e00685b8ef7859ae98f596cc95bf88ce358fed2500f",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_int8.mlmodelc/model.mil",
        1_089_283,
        "9f54db0ae47592569f61b4792e431ef1743d10e0a19788e4a88d59e4804172e0",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_int8.mlmodelc/weights/weight.bin",
        599_537_984,
        "1b26ffb24eec5f5c72e29bb1eb2474151a3f47d33e4a4784937f1288bca29525",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc/analytics/coremldata.bin",
        243,
        "ecc06eb0199c59802b50d02868a41392a629f5f6b4004a238ce4d4fd9e81f29f",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc/coremldata.bin",
        559,
        "5767297bf220f4c57039421631b6dffb9749fbebcfc4990de04a5a6233a730e3",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc/metadata.json",
        3_394,
        "09a2349f81e8c22829a034df25350c4d969771ed4faf2198836e5d72affc3e96",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc/model.mil",
        906_091,
        "cb2893ce47c09f7742d28dbe4d5199d97a572c8698b5d5d0864e9047e002b38a",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc/weights/weight.bin",
        594_120_320,
        "6956eda121ca947bbe094df7eb8ca79fcc14a673aa3412b3ac437377291a9ae9",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_joint_decision_single_step.mlmodelc/analytics/coremldata.bin",
        243,
        "07dc3bb72c56aa7aa0e43173a4f89bf8474f28b110395a4123b266ace6526794",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_joint_decision_single_step.mlmodelc/coremldata.bin",
        560,
        "8148c3f4980957565f5bbe05cff27f20c38f9e79b23c3bac19c0c218901c92ec",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_joint_decision_single_step.mlmodelc/metadata.json",
        3_262,
        "7cfe900ed38b8e564809b0972801741af1e93a267d491cf8a6b0e246b28c38c2",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_joint_decision_single_step.mlmodelc/model.mil",
        9_613,
        "6885efe2bffe960ac1220d89d6dca61e4eb5c09e454fcc8250d8cace3ab13fa5",
    ),
    ModelFile::new(
        "coreml/nemotron_unified_joint_decision_single_step.mlmodelc/weights/weight.bin",
        7_384_000,
        "2b69d8d77dbd0b57f949a2ca705ff49c179a65c241241a98bb16fa5a4e6e6acc",
    ),
    ModelFile::new("coreml/vocab.json", 67_489, "09ae4e49089dd601216ec052dd8bbd474a3709db6e332478ce6a54e47da2ad22"),
];

#[cfg(test)]
mod tests {
    use super::{FILES, MODEL};
    use crate::nemotron::{blob, engine, parts};

    #[test]
    fn everything_the_engine_loads_is_listed() {
        for dir in [parts::LIVE, parts::OFFLINE] {
            let prefix = format!("{dir}/");
            assert!(FILES.iter().any(|file| file.path.starts_with(&prefix)), "{dir} isn't in FILES");
        }
        for dir in [parts::DECODER, parts::JOINT] {
            for rel in [blob::MODEL_MIL, blob::WEIGHT_BIN] {
                let path = format!("{dir}/{rel}");
                assert!(FILES.iter().any(|file| file.path == path), "{path} isn't in FILES");
            }
        }
        assert!(FILES.iter().any(|file| file.path == engine::VOCABULARY), "{} isn't in FILES", engine::VOCABULARY);
    }

    #[test]
    fn the_model_is_1_2_gb() {
        assert_eq!(MODEL.size_bytes() / 100_000_000, 12);
    }
}
