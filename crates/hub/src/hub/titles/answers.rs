//! A malformed answer leaves both the visible title and the last good description alone.
use protocol::model::Title;
use protocol::short_text::one_line;
use serde_json::Value;

use crate::store::titles::updates::Task;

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

pub(super) fn workspace(raw: &str) -> Option<Title> {
    let answer = fields(raw, &["workspace"])?;
    Title::from_first_line(answer["workspace"].as_str()?)
}

pub(super) fn chat(raw: &str, mut previous: Task) -> Option<(Option<Title>, Task)> {
    let answer = fields(raw, &["chat", "goal", "focus", "transition"])?;
    let title = if answer["chat"].is_null() { None } else { Some(Title::from_first_line(answer["chat"].as_str()?)?) };
    let goal = one_line(answer["goal"].as_str()?, 360);
    if goal.is_empty() {
        return None;
    }
    let focus = answer["focus"].as_str().map(|s| one_line(s, 160));
    let responsibility = match answer["transition"].as_str()? {
        "same" => previous.responsibility.unwrap_or_else(|| goal.clone()),
        "refine" => goal.clone(),
        change @ ("new" | "resume_1" | "resume_2") => {
            let next = if change == "new" {
                goal.clone()
            } else {
                let i = usize::from(change == "resume_2");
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
        _ => return None,
    };
    Some((
        title,
        Task { responsibility: Some(responsibility), goal: Some(goal), focus, earlier_goals: previous.earlier_goals },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hub_and_the_eval_read_the_same_answers() {
        let mut current = None;
        let mut task = Task::default();
        for line in include_str!("../../../../../tools/title-eval/answers.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let raw = case["raw"].as_str().unwrap();
            if let Some(expected) = case.get("workspace") {
                assert_eq!(serde_json::json!(workspace(raw)), *expected, "{raw}");
            } else if let Some((title, next)) = chat(raw, task.clone()) {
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
