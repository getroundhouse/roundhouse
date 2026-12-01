use serde::{Deserialize, Serialize};

use super::ToolServerHeader;

crate::tokens!(
    /// Sent in a header of each request.
    ToolServerKey,
);

/// It never holds what the server knows the person by.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerAuth {
    /// By a key, sent in `header`.
    Key { header: ToolServerHeader },
    /// Which the hub keeps and renews.
    SignIn { status: ToolSignInStatus },
    /// As one that anyone who can reach it can use.
    Neither,
    /// From a newer peer, or a newer build's row.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolSignInStatus {
    /// Though its tokens can have ended while its authorization server can't be reached.
    Works,
    /// Its authorization server refused to renew it, or it has ended and nothing renews it.
    NeedsSignIn,
    /// The server refused a call for want of more, so signing in again asks to be allowed that too.
    NeedsMoreAccess,
    /// From a newer peer, or a newer build's row.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerAuthGiven {
    /// Both are as the person typed them, for the hub to check. The key is all the header is to hold, its scheme
    /// included, though the hub gives one in `Authorization` with no space in it, so with no scheme, `Bearer`.
    Key {
        header: String,
        key: ToolServerKey,
    },
    Neither,
    /// From a newer client, which the hub refuses.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerAuthEdit {
    /// As [`ToolServerAuthGiven::Key`] says.
    Key {
        header: String,
        /// `None` keeps the one the server has.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<ToolServerKey>,
        /// So a key for one server is never sent to another that a second client has moved it to meanwhile.
        url: String,
    },
    Neither,
    /// From a newer client, which the hub refuses.
    #[serde(other)]
    Unknown,
}
