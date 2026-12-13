//! What starting a workspace says back to the agent.

use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{FollowEnd, FollowNews, FollowOf};
use protocol::worker::WorkspaceStarted;

use crate::asks::Unheard;
use crate::tools::mcp::Called;

/// Said for every way the hub may not have heard, since the workspace may have been started, and calling again would
/// start another.
const MAY_HAVE_STARTED: &str = "so the workspace may have been started. Don't call start_workspace again for this \
    prompt, since each call starts another. Ask the person, who sees it in the sidebar.";

/// Its link, then that its start is followed, or how that ended for an ask heard again.
pub(super) fn started(WorkspaceStarted { follow, .. }: &WorkspaceStarted) -> Called {
    let followed = Link::Follow(follow.id.clone());
    let FollowOf::Start { workspace: id } = &follow.of else {
        return Called::failed(format!(
            "Roundhouse answered with {followed}, which doesn't follow a workspace's start."
        ));
    };
    let following = match follow.ended {
        None => format!(
            "Now following its start until its chat's agent has your prompt: {followed}. To end it early, give \
             stop_following its link."
        ),
        Some(ended) => {
            let how = FollowNews::of_end(follow).map_or_else(|| ended_as(ended.how).to_string(), |news| news.said());
            format!("{how}, which ended {followed}.")
        }
    };
    Called::text(format!("Started {}. {following}", Link::Workspace(id.clone())))
}

/// How a start's follow ended, as its news says it, without what only the news names, such as the chat.
fn ended_as(how: FollowEnd) -> &'static str {
    match how {
        FollowEnd::PromptTaken => "Its chat's agent has your prompt",
        FollowEnd::PromptNotTaken => "Your prompt never reached its chat's agent",
        FollowEnd::NotMade => "Roundhouse couldn't make it, so it's gone",
        FollowEnd::Cancelled => "You stopped following its start",
        FollowEnd::CalledOffByPerson
        | FollowEnd::Merged
        | FollowEnd::Closed
        | FollowEnd::Conflicts
        | FollowEnd::ChecksFailed
        | FollowEnd::ChangesRequested
        | FollowEnd::LeftQueue
        | FollowEnd::Draft
        | FollowEnd::ChecksPassed
        | FollowEnd::NoPullRequest
        | FollowEnd::StackChanged
        | FollowEnd::NeedsRebase
        | FollowEnd::TimedOut
        | FollowEnd::Unavailable
        | FollowEnd::Replaced
        | FollowEnd::Unknown => "Roundhouse stopped following its start",
    }
}

/// `why` is a sentence, which is given its full stop if it hasn't one.
pub(super) fn refused(why: &str) -> Called {
    let stop = if why.ends_with('.') { "" } else { "." };
    Called::failed(format!("Roundhouse didn't start a workspace: {why}{stop}"))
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
    Called::failed(format!("{why}, {MAY_HAVE_STARTED}"))
}
