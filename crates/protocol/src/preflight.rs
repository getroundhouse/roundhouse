//! One read-only question about a prospective launch. The hub writes a single [`Asked`] to the route
//! [`crate::provider::OpenPreflight`] opened, and keeps stdin open until the reply arrives. Closing stdin cancels it.
//!
//! There's no hello, since the stream carries one question, and [`VERSION`] goes up only for a break.

use serde::{Deserialize, Serialize};

use crate::model::AgentLogin;

pub const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Debug)]
pub struct Asked {
    /// The oldest version that has what's asked. An endpoint answers one newer than its own version with
    /// [`crate::client::ErrorCode::Unsupported`].
    pub version: u32,
    #[serde(flatten)]
    pub question: Question,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "question", rename_all = "snake_case")]
pub enum Question {
    /// Replies with [`crate::client::Outcome`] of [`crate::capability::settings::ModelCatalog`].
    Models {
        login: Option<AgentLogin>,
        #[serde(default, skip_serializing_if = "crate::model::CliSource::is_managed")]
        cli_source: crate::model::CliSource,
    },
    /// A newer hub's question, answered with [`crate::client::ErrorCode::Unsupported`].
    #[serde(other)]
    Unknown,
}
