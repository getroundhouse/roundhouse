use client_core::tasks::Says;
use client_core::tool_servers::ToolServerNames;
use client_core::waits::{watched, why_it_ended};
use protocol::event::{Again, AgentTask, EndedTask, RequestFailure, TaskKind};

use super::printer::how_it_ended;

pub(super) fn own_turn(ended: &[EndedTask], servers: &ToolServerNames) -> String {
    let each = ended.iter().map(|ended| {
        if ended.task.kind == TaskKind::Wait {
            let how = how_it_ended(ended.outcome);
            let (what, why) = match &ended.wait {
                Some(wait) => (watched(&wait.watching), wait.ended.map_or(how, |ended| why_it_ended(ended.how))),
                None => ("a pull request".to_string(), how),
            };
            return format!("waited on {what} ({why})");
        }
        let what = named(&ended.task, servers);
        format!("{what} {}", how_it_ended(ended.outcome))
    });
    let each: Vec<String> = each.collect();
    if each.is_empty() {
        return "the agent picked up by itself".to_string();
    }
    format!("the agent picked up by itself, after: {}", each.join("; "))
}

pub(super) fn request_failed(failure: &RequestFailure, again: Option<Again>) -> String {
    match again {
        Some(again) => format!("request failed again, {} times in a row: {}", again.times, failure.message),
        None => format!("request failed: {}", failure.message),
    }
}

pub(super) fn named(task: &AgentTask, servers: &ToolServerNames) -> String {
    Says::of(task, servers).map_or_else(|| task.id.to_string(), Says::into_words)
}
