//! The hub hands this object to the agent. A worker reading its queue or transcript shows the same event.
use serde_json::{Value, json};

use crate::link::Link;
use crate::model::{ChatNews, FollowNews, SetupStatus, StoppedBy};
use crate::prompt::PromptFrom;

pub const STOPPED_BY_PERSON: &str = "Don't start another follow unless the person asks.";

/// Keep the recorded text as a fallback for news from a newer build.
pub fn follow_prompt(from: &PromptFrom) -> Option<Value> {
    let PromptFrom::Follow { follow, news } = from else { return None };
    let ended = news.ends_it()?;
    let mut item =
        if let FollowNews::Chat { session, event } = news { chat_notice(session, event) } else { json!(news) };
    item["from"] = json!("roundhouse");
    item["follow_id"] = json!(follow);
    item["follow_ended"] = json!(ended);
    if let Some(id) = item["workspace"].as_str() {
        item["workspace"] = json!(Link::Workspace(id.into()).to_string());
    }
    if let Some(map) = item.as_object_mut()
        && let Some(Value::String(id)) = map.remove("session")
    {
        item["chat"] = json!(Link::Session(id.into()).to_string());
    }
    if let FollowNews::PromptTaken { setup: status, .. } = news {
        item["setup"] = setup(*status);
    }
    if let FollowNews::StoppedByPerson { .. } = news {
        item["instruction"] = json!(STOPPED_BY_PERSON);
    }
    Some(item)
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

fn chat_notice(session: &crate::model::SessionId, event: &ChatNews) -> Value {
    let mut item =
        if matches!(event, ChatNews::PlanWaiting { .. }) { json!({"happened":"plan_waiting"}) } else { json!(event) };
    item["chat"] = json!(Link::Session(session.clone()).to_string());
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
                StoppedBy::Chat { session } => json!(Link::Session(session.clone()).to_string()),
                StoppedBy::Person => json!("person"),
                StoppedBy::Unknown => json!("unknown"),
            }
        }
        ChatNews::StoppedByPerson => item["instruction"] = json!(STOPPED_BY_PERSON),
        ChatNews::ChatClosed
        | ChatNews::WorkspaceArchived
        | ChatNews::TurnEnded { .. }
        | ChatNews::Asked { .. }
        | ChatNews::Failed { .. }
        | ChatNews::Unknown => {}
    }
    item
}
