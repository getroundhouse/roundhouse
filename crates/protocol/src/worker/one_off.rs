//! What a hub asks of an agent's CLI outside any session. Sending one again only asks again.

use serde::{Deserialize, Serialize};

use crate::attachment::NewAttachment;
use crate::model::{AgentKind, AgentLogin};

/// Asks a small model of `agent`'s for a title for `prompt`, in a one-off call.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TitleFor {
    #[serde(default, skip_serializing_if = "crate::model::CliSource::is_managed")]
    pub cli_source: crate::model::CliSource,
    pub agent: AgentKind,
    pub prompt: String,
    /// Read with its words, since a prompt such as "how do we fix this?" can be about a screenshot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<NewAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<AgentLogin>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TitleReply {
    /// As the model answered, which can be anything.
    pub title: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountFor {
    #[serde(default, skip_serializing_if = "crate::model::CliSource::is_managed")]
    pub cli_source: crate::model::CliSource,
    pub agent: AgentKind,
    /// `None` reads the account this machine's CLI is logged in to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<AgentLogin>,
}
