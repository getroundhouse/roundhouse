use serde::{Deserialize, Serialize};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OtherBuild {
    /// `None` where the worker's hello named none, which is another build all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub said: Option<String>,
}
