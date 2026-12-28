//! What starting a workspace says back to the agent.

use protocol::link::Link;
use protocol::model::{Follow, FollowOf};
use serde_json::json;

use crate::hub::tools::mcp::Called;

pub(super) fn started(follow: &Follow) -> Called {
    let FollowOf::Start { workspace } = &follow.of else {
        return refused("refused", "that key started something else");
    };
    let body = json!({"workspace":Link::Workspace(workspace.clone()).to_string()});
    crate::hub::tools::mcp::follows::receipt(body, follow)
}

/// `why` is a sentence, which is given its full stop if it hasn't one.
pub(super) fn refused(code: &str, why: &str) -> Called {
    let stop = if why.ends_with('.') { "" } else { "." };
    Called::error(code, format!("Roundhouse didn't start a workspace: {why}{stop}"))
}
