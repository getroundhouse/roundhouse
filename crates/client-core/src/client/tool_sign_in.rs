//! What a start comes to with no page, and what a refusal means, are worded by [`crate::tool_sign_ins`].

use protocol::client::tool_sign_ins::{
    ToolSignInBegun, ToolSignInCancel, ToolSignInFinish, ToolSignInReturned, ToolSignInStart, ToolSignInTo,
};
use protocol::model::{ToolServer, ToolSignInId};

use super::{Connection, Result};

impl Connection {
    /// `id` is a new one from [`new_tool_sign_in_id`], and the person is sent back to `redirect`, where the client
    /// listens. It can take as long as 30 seconds.
    pub fn tool_sign_in_start(&self, id: &ToolSignInId, to: ToolSignInTo, redirect: String) -> Result<ToolSignInBegun> {
        self.call(ToolSignInStart { id: id.clone(), to, redirect })
    }

    /// `returned` is the whole query the person was sent back with.
    pub fn tool_sign_in_finish(&self, id: &ToolSignInId, returned: ToolSignInReturned) -> Result<ToolServer> {
        self.call(ToolSignInFinish { id: id.clone(), returned })
    }

    pub fn tool_sign_in_cancel(&self, id: &ToolSignInId) -> Result<()> {
        self.call(ToolSignInCancel { id: id.clone() })
    }
}

/// A new ID for a sign-in to a tool server, chosen by the client, so sending its start again is the same sign-in.
pub fn new_tool_sign_in_id() -> ToolSignInId {
    ToolSignInId::from(uuid::Uuid::new_v4().to_string())
}

/// A new attempt. Sending a request again or asking for consent again keeps the same ID.
pub fn new_account_sign_in_id() -> protocol::model::AccountSignInId {
    uuid::Uuid::new_v4().to_string().into()
}
