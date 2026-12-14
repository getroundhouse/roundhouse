//! A follow receipt describes the observation that started or ended it, including a retried call.
use protocol::link::Link;
use protocol::model::{Follow, FollowEnd, FollowOf};
use protocol::worker::FollowAnswer;
use serde_json::{Value, json};

use crate::hub::tools::mcp::values::time;
use crate::hub::tools::mcp::{Called, pull_requests};

pub(super) fn started(FollowAnswer { follow, already, earlier }: &FollowAnswer) -> Called {
    let FollowOf::PullRequests(of) = &follow.of else {
        return Called::error("unexpected_follow", "The hub returned a different kind of follow. Check get_chat.");
    };
    let Some(watch) = &of.watch else {
        return Called::error(
            "missing_snapshot",
            "Check get_chat for this follow. The hub returned no pull request read.",
        );
    };
    let mut body = pull_requests::watch(watch);
    body["until"] = json!(of.until);
    body["change"] = json!(match earlier {
        _ if follow.ended.is_some() => "ended",
        None => "started",
        Some(previous) if *previous == of.until => "unchanged",
        Some(_) => "updated",
    });
    if let Some(previous) = earlier {
        body["previous_until"] = json!(previous);
    }
    if follow.ended.is_none() && !already.is_empty() {
        body["existing_problems"] = json!(already);
    }
    receipt(body, follow)
}

pub(super) fn stopped(follow: &Follow) -> Called {
    let Some(ended) = follow.ended else {
        return Called::error("still_following", format!("Roundhouse didn't stop follow {}.", follow.id));
    };
    let mut body = json!({"already_ended":ended.how != FollowEnd::Cancelled});
    match &follow.of {
        FollowOf::PullRequests(of) => {
            body["pull_requests"] = json!(of.followed());
            body["until"] = json!(of.until);
            if let Some(watch) = &of.watch
                && !watch.affected.is_empty()
            {
                body["affected"] = json!(watch.affected);
            }
        }
        FollowOf::Start { workspace } => body["workspace"] = json!(Link::Workspace(workspace.clone()).to_string()),
        FollowOf::Chat { session } => body["chat"] = json!(Link::Session(session.clone()).to_string()),
        FollowOf::Unknown => {}
    }
    receipt(body, follow)
}

pub(in crate::hub::tools::mcp) fn receipt(mut body: Value, follow: &Follow) -> Called {
    body["follow_id"] = json!(follow.id);
    body["follow_ended"] = json!(follow.ended.is_some());
    if let Some(ended) = follow.ended {
        body["end_reason"] = json!(ended.how);
        body["ended_at"] = json!(time(ended.at_ms));
        if ended.how == FollowEnd::CalledOffByPerson {
            body["instruction"] = json!(protocol::worker::reads::STOPPED_BY_PERSON);
        }
    }
    Called::record(body)
}
