//! A malformed answer leaves both the visible title and the last good description alone.
use protocol::event::titles::{Reason, TitleContext, Transition};
use protocol::model::Title;
use protocol::short_text::one_line;
use serde_json::Value;

use crate::store::titles::decisions::ChatProposal;

pub(super) const CHAT: &str = include_str!("../../../../../tools/title-eval/chat.txt");
pub(super) const WORKSPACE: &str = include_str!("../../../../../tools/title-eval/workspace.txt");

fn fields(raw: &str, expected: &[&str]) -> Option<Value> {
    if raw.len() > 16 * 1024 {
        return None;
    }
    let raw = raw.trim();
    let body = if let Some(rest) = raw.strip_prefix("```") {
        rest.strip_prefix("json").unwrap_or(rest).strip_suffix("```")?.trim()
    } else {
        raw
    };
    let value: Value = serde_json::from_str(body).ok()?;
    let object = value.as_object()?;
    if object.len() != expected.len() {
        return None;
    }
    for key in expected {
        let field = object.get(*key)?;
        if !field.is_null() {
            let s = field.as_str()?.trim();
            if s.is_empty() || s.eq_ignore_ascii_case("null") {
                return None;
            }
        }
    }
    Some(value)
}

fn title(value: &Value) -> Result<Option<Title>, Reason> {
    if value.is_null() {
        return Ok(None);
    }
    value.as_str().and_then(Title::from_first_line).map(Some).ok_or(Reason::InvalidReply)
}

pub(super) fn workspace(raw: &str) -> Result<Option<Title>, Reason> {
    let answer = fields(raw, &["workspace"]).ok_or(Reason::InvalidReply)?;
    title(&answer["workspace"])
}

pub(super) fn chat(raw: &str, mut previous: TitleContext) -> Option<ChatProposal> {
    let answer = fields(raw, &["chat", "goal", "focus", "transition"])?;
    let title = title(&answer["chat"]).ok()?;
    let goal = one_line(answer["goal"].as_str()?, 360);
    if goal.is_empty() {
        return None;
    }
    let focus = answer["focus"].as_str().map(|s| one_line(s, 160));
    let transition: Transition = serde_json::from_value(answer["transition"].clone()).ok()?;
    let responsibility = match transition {
        Transition::Same => previous.responsibility.unwrap_or_else(|| goal.clone()),
        Transition::Refine => goal.clone(),
        Transition::New | Transition::Resume1 | Transition::Resume2 => {
            let next = if transition == Transition::New {
                goal.clone()
            } else {
                let i = usize::from(transition == Transition::Resume2);
                if i >= previous.earlier_goals.len() {
                    return None;
                }
                previous.earlier_goals.remove(i)
            };
            if let Some(old) = previous.responsibility {
                previous.earlier_goals.retain(|item| item != &old);
                previous.earlier_goals.insert(0, old);
            }
            previous.earlier_goals.retain(|item| item != &next);
            previous.earlier_goals.truncate(2);
            next
        }
        Transition::Unknown => return None,
    };
    Some(ChatProposal {
        title,
        context: TitleContext {
            responsibility: Some(responsibility),
            goal: Some(goal),
            focus,
            earlier_goals: previous.earlier_goals,
        },
        transition,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hub_and_the_eval_read_the_same_answers() {
        let mut current = None;
        let mut task = TitleContext::default();
        for line in include_str!("../../../../../tools/title-eval/answers.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let raw = case["raw"].as_str().unwrap();
            if let Some(expected) = case.get("workspace") {
                if case["invalid"] == true {
                    assert_eq!(workspace(raw), Err(Reason::InvalidReply), "{raw}");
                } else {
                    assert_eq!(serde_json::json!(workspace(raw).unwrap()), *expected, "{raw}");
                }
            } else if let Some(ChatProposal { title, context: next, .. }) = chat(raw, task.clone()) {
                current = title.or(current);
                task = next;
                assert_eq!(serde_json::json!(current), case["chat"], "{raw}");
                assert_eq!(serde_json::json!(task), case["task"], "{raw}");
            } else {
                assert!(case.get("task").is_none(), "{raw}");
            }
        }
    }
}
