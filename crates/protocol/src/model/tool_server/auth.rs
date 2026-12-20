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
    /// By a sign-in, which the hub keeps and renews.
    SignIn { status: ToolSignInStatus },
    /// By neither, as a server anyone who can reach it can use.
    Neither,
    /// One a newer peer sent, or a newer build's row holds, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolSignInStatus {
    /// The sign-in works, though its tokens can have ended while its authorization server can't be reached.
    Works,
    /// Its authorization server refused to renew it, or it has ended and nothing renews it.
    NeedsSignIn,
    /// The server refused a call for want of more, so signing in again asks to be allowed that too.
    NeedsMoreAccess,
    /// Renewal needs working client credentials. Keep the grant and retry.
    CantRenew,
    /// One a newer peer sent, or a newer build's row holds, which this build doesn't know.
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
    /// One a newer client sent, which the hub refuses.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerAuthEdit {
    /// See [`ToolServerAuthGiven::Key`].
    Key {
        header: String,
        /// `None` keeps the one the server has.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<ToolServerKey>,
        /// The URL the key is given for, so a key for one server is never sent to another that a second client has
        /// moved it to meanwhile.
        url: String,
    },
    Neither,
    /// One a newer client sent, which the hub refuses.
    #[serde(other)]
    Unknown,
}
