//! What starting a workspace says back to the agent.

use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::FollowOf;
use protocol::worker::WorkspaceStarted;
use serde_json::json;

use crate::asks::Unheard;
use crate::tools::mcp::Called;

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
    crate::tools::follows::receipt(body, follow)
}

/// `why` is a sentence, which is given its full stop if it hasn't one.
pub(super) fn refused(code: &str, why: &str) -> Called {
    let stop = if why.ends_with('.') { "" } else { "." };
    Called::error(code, format!("Roundhouse didn't start a workspace: {why}{stop}"))
}

/// The hub's words, or for a hub from before it could start one, which refuses the ask as one it doesn't know, that.
pub(super) fn refused_by_hub(refusal: &ApiError) -> String {
    if refusal.code == ErrorCode::Unsupported {
        return "this hub can't start workspaces until it's updated".to_string();
    }
    refusal.message.clone()
}

pub(super) fn unheard(unheard: &Unheard) -> Called {
    let why = match unheard {
        Unheard::Late(_) => "Roundhouse didn't answer within a minute",
        Unheard::Gone | Unheard::Uncertain => "Roundhouse's hub went away before it answered",
    };
    Called::error("start_unconfirmed", format!("{why}, {MAY_HAVE_STARTED}"))
}
