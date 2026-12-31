//! A hub's built-in tools are fixed for its lifetime. The worker compares the list a run saw
//! with the applicable list on its next connection.

use serde_json::Value;

/// Only for comparing lists. A fingerprint confers no authority to use a tool.
pub type Fingerprint = [u8; 20];

pub fn fingerprint(tools: &Value) -> Fingerprint {
    sha1_smol::Sha1::from(tools.to_string()).digest().bytes()
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolCatalog {
    #[n(1)]
    pub tools: Fingerprint,
    #[n(2)]
    pub with_questions: Fingerprint,
}

impl ToolCatalog {
    pub fn for_run(&self, questions: bool) -> Fingerprint {
        if questions { self.with_questions } else { self.tools }
    }
}
