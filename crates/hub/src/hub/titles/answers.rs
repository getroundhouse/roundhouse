//! A malformed answer leaves both the visible title and the last good description alone.
use protocol::model::Title;
use protocol::short_text::one_line;
use serde_json::Value;

use crate::store::titles::updates::Task;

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
    fn a_step_preserves_the_assignment_and_a_return_restores_it() {
        let next = |task, goal: &str, change: &str| {
            let answer = serde_json::json!({"chat":null,"goal":goal,"focus":null,"transition":change});
            let (title, task) = chat(&answer.to_string(), task).unwrap();
            assert!(title.is_none());
            task
        };
        let task = next(Task::default(), "Faster CI", "same");
        let task = next(task, "Time layout", "same");
        let task = next(task, "Grouped mail", "new");
        let task = next(task, "Grouped CI alerts", "refine");
        let task = next(task, "CSV export", "new");
        let task = next(task, "Speed up tests", "resume_2");
        assert_eq!(task.responsibility.as_deref(), Some("Faster CI"));
        assert_eq!(task.earlier_goals, ["CSV export", "Grouped CI alerts"]);
    }

    #[test]
    fn a_missing_field_or_invalid_return_rejects_the_whole_answer() {
        for answer in [
            r#"{"goal":"Build","focus":null,"transition":"same"}"#,
            r#"{"chat":"Build speed","goal":"CI","focus":null,"transition":"resume_1"}"#,
            r#"{"chat":"Build speed","goal":"CI","focus":null,"transition":"other"}"#,
        ] {
            assert!(chat(answer, Task::default()).is_none());
        }
        assert!(workspace(r#"{"workspace":"null"}"#).is_none());
        assert_eq!(workspace("```json\n{\"workspace\":\"Build speed\"}\n```").as_deref(), Some("Build speed"));
    }
}
