use serde::{Deserialize, Serialize};

use crate::model::ModelName;
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelReroute {
    #[n(1)]
    pub from: ModelName,
    #[n(2)]
    pub to: ModelName,
    /// How many entries in `TurnEnded.models` precede this report. Its target can be among them.
    #[serde(default, skip_serializing_if = "crate::skipped::is_zero")]
    #[n(3)]
    pub after_models: u64,
    /// From the start of the turn until the hub heard the report. Absent without a known start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub after_ms: Option<u64>,
}
