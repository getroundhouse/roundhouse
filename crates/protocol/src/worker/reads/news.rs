//! The hub hands this object to the agent. A worker reading its queue or transcript shows the same event.
use serde_json::{Value, json};

use crate::link::Link;
use crate::model::{FollowNews, SetupStatus};
use crate::prompt::PromptFrom;

pub const STOPPED_BY_PERSON: &str = "Don't start another follow unless the person asks.";

/// Keep the recorded text as a fallback for news from a newer build.
pub fn follow_prompt(from: &PromptFrom) -> Option<Value> {
    let PromptFrom::Follow { follow, news } = from else { return None };
    let ended = news.ends_it()?;
    let mut item = json!(news);
    item["from"] = json!("roundhouse");
    item["follow"] = json!(Link::Follow(follow.clone()).to_string());
    item["ended"] = json!(ended);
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
