//! What starting a workspace says back to the agent.

use protocol::link::Link;
use protocol::model::FollowOf;
use protocol::worker::WorkspaceStarted;
use serde_json::json;

use crate::hub::tools::mcp::Called;

/// Said for every way the hub may not have heard, since the workspace may have been started, and calling again would
/// start another.
const MAY_HAVE_STARTED: &str = "so the workspace may have been started. Don't call start_workspace again for this \
    prompt, since each call starts another. Ask the person, who sees it in the sidebar.";

pub(super) fn started(WorkspaceStarted { follow, .. }: &WorkspaceStarted) -> Called {
    let FollowOf::Start { workspace } = &follow.of else {
        return Called::error(
            "unexpected_follow",
            format!("The hub returned an unexpected follow, {MAY_HAVE_STARTED}"),
        );
    };
    let body = json!({"workspace":Link::Workspace(workspace.clone()).to_string()});
    crate::hub::tools::mcp::follows::receipt(body, follow)
}

/// `why` is a sentence, which is given its full stop if it hasn't one.
pub(super) fn refused(code: &str, why: &str) -> Called {
    let stop = if why.ends_with('.') { "" } else { "." };
    Called::error(code, format!("Roundhouse didn't start a workspace: {why}{stop}"))
}
