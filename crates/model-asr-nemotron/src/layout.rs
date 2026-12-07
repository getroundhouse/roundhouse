//! Where Core ML's export keeps each part, in the directory the engine loads it from, as `crate::files::core_ml` lists them.

pub(crate) const LIVE: &str = "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc";
pub(crate) const OFFLINE: &str = "coreml/nemotron_unified_encoder_int8.mlmodelc";
pub(crate) const DECODER: &str = "coreml/nemotron_unified_decoder.mlmodelc";
pub(crate) const JOINT: &str = "coreml/nemotron_unified_joint_decision_single_step.mlmodelc";
pub(crate) const VOCABULARY: &str = "coreml/vocab.json";
