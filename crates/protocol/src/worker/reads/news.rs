//! The hub hands this object to the agent. A worker reading its queue or transcript shows the same event.
use serde_json::{Value, json};

use crate::link::Link;
use crate::model::{ChatNews, FollowNews, SetupStatus, StoppedBy};
use crate::prompt::PromptFrom;

/// Keep the recorded text as a fallback for news from a newer build.
pub fn follow_prompt(from: &PromptFrom) -> Option<Value> {
    let PromptFrom::Follow { follow, news } = from else { return None };
    let ended = news.ends_it()?;
    let mut item = follow_event(news);
    item["from"] = json!("roundhouse");
    item["follow_id"] = json!(follow);
    item["follow_ended"] = json!(ended);
    if let Some(id) = item["workspace"].as_str() {
        item["workspace"] = json!(Link::Workspace(id.into()).to_string());
    }
    if let Some(map) = item.as_object_mut()
        && let Some(Value::String(id)) = map.remove("session")
    {
        item["chat"] = json!(Link::Chat(id.into()).to_string());
    }
    if let FollowNews::PromptTaken { setup: status, .. } = news {
        item["setup"] = setup(*status);
    }
    Some(item)
}

/// The same check details go in the initial receipt and in a later prompt.
pub fn follow_event(news: &FollowNews) -> Value {
    if let FollowNews::Chat { chat, event } = news {
        return chat_notice(chat, event);
    }
    if let FollowNews::CheckFailure { pull_request, checks, check_revision, until, early } = news {
        let happened = if *early { "early_check_failure" } else { "checks_failed" };
        let mut item = json!({"happened": happened, "pull_request": pull_request, "checks": checks, "until": until});
        if let Some(revision) = check_revision {
            item["check_revision"] = json!(revision);
        }
        return item;
    }
    json!(news)
}

pub fn counts(tasks: &[crate::event::TaskKind]) -> Value {
    let mut counts = json!({});
    for task in tasks {
        if let Value::String(key) = json!(task) {
            let n = counts[&key].as_u64().unwrap_or(0);
            counts[key] = json!(n + 1);
        }
    }
    counts
}

pub fn setup(s: SetupStatus) -> Value {
    match s {
        SetupStatus::NotStarted => json!({"state":"not_started"}),
        SetupStatus::Running => json!({"state":"running"}),
        SetupStatus::Succeeded => json!({"state":"succeeded"}),
        SetupStatus::Failed { code: Some(code) } => json!({"state":"failed","exit_code":code}),
        SetupStatus::Failed { code: None } => json!({"state":"failed"}),
        SetupStatus::Unknown => json!({"state":"unknown"}),
    }
}

fn chat_notice(chat: &crate::model::ChatId, event: &ChatNews) -> Value {
    let mut item =
        if matches!(event, ChatNews::PlanWaiting { .. }) { json!({"happened":"plan_waiting"}) } else { json!(event) };
    item["chat"] = json!(Link::Chat(chat.clone()).to_string());
    match event {
        ChatNews::TurnEnded { background, .. } if !background.is_empty() => item["background"] = counts(background),
        ChatNews::Proposed { proposal, .. } => {
            item["proposal"] = json!(Link::Proposal(proposal.clone()).to_string());
        }
        ChatNews::PermissionRequested { .. } | ChatNews::PlanWaiting { .. } => {
            item["requires_person"] = json!(true);
        }
        ChatNews::TurnStopped { stopped_by, .. } => {
            item["stopped_by"] = match stopped_by {
                StoppedBy::Chat { chat } => json!(Link::Chat(chat.clone()).to_string()),
                StoppedBy::Person => json!("person"),
                StoppedBy::Unknown => json!("unknown"),
            }
        }
        ChatNews::StoppedByPerson
        | ChatNews::ChatClosed
        | ChatNews::WorkspaceArchived
        | ChatNews::TurnEnded { .. }
        | ChatNews::Asked { .. }
        | ChatNews::Failed { .. }
        | ChatNews::Unknown => {}
    }
    item
}
