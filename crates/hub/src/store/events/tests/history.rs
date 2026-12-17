use protocol::capability::calls::CallOutput;
use protocol::capability::conversation::{HistoryFormat, HistoryItem};
use protocol::event::EventBody;
use protocol::fixtures::events::{command, replied, text, typed_result, user_prompt};
use protocol::model::{AgentKind, SessionId};

use crate::store::Places;
use crate::store::tests::store_with_session;

fn switched() -> EventBody {
    EventBody::AgentChanged {
        from: AgentKind::Claude,
        to: AgentKind::Codex,
        from_name: "First".into(),
        to_name: "Next".into(),
        history: HistoryFormat::Messages,
    }
}

#[test]
fn a_handoff_keeps_whole_pairs_and_one_copy_of_the_reply_even_when_the_switch_is_on_another_page() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let add = |body| store.append(&id, None, &body, Some("never share raw"), None, None).unwrap().event;
    let dropped = add(user_prompt("dropped"));
    add(EventBody::PromptDropped { prompt: dropped.seq });
    let prompt = add(user_prompt("check")).seq;
    add(EventBody::PromptTaken { prompt });
    add(command("m", "first", "pwd", None));
    add(command("m", "second", "ls", None));
    add(typed_result("second", CallOutput::Words { text: "notes".into() }, false));
    add(text("done", "found it"));
    let end = add(replied("found it", 1, 0.0));
    assert!(store.pending_history(&id).unwrap().is_empty());
    add(switched());
    add(user_prompt("next"));
    let history = store.pending_history(&id).unwrap();
    let [HistoryItem::User { text }, HistoryItem::Tool { input, output, .. }, HistoryItem::Assistant { text: answer }] =
        history.as_slice()
    else {
        panic!("unexpected history {history:?}")
    };
    assert_eq!(text, "check");
    assert!(input.contains("ls") && output.contains("notes"));
    assert_eq!(answer, "found it");
    assert!(!serde_json::to_string(&history).unwrap().contains("never share raw"));
    let page = Places { subagent: None, from: end.place, through: None };
    let (events, _) = store.read_places(&id, page, 1, u64::MAX, false).unwrap();
    assert_eq!(events[0].answered_by, Some(AgentKind::Claude));
}

#[test]
fn the_agents_proposed_plan_is_shared_without_approval_details_or_a_subagents_plan() {
    use protocol::fixtures::{approval_request, cancelled, plan, to_run};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let add = |body| store.append(&id, None, &body, None, None, None).unwrap();
    let prompt = add(user_prompt("plan")).event.seq;
    add(EventBody::PromptTaken { prompt });
    let mut other = approval_request("a", plan("other"));
    other.asked_by = Some("subagent".into());
    add(other.into());
    add(cancelled("a"));
    add(approval_request("b", to_run("not run")).into());
    add(cancelled("b"));
    add(approval_request("c", plan("Keep the timeout.")).because("not part of the plan").into());
    add(cancelled("c"));
    add(switched());
    assert_eq!(
        store.pending_history(&id).unwrap(),
        [
            HistoryItem::User { text: "plan".into() },
            HistoryItem::Assistant { text: "Proposed plan\n\nKeep the timeout.".into() }
        ]
    );
}

#[test]
fn a_long_history_keeps_the_newest_words_and_truncates_at_character_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let add = |body| store.append(&id, None, &body, None, None, None).unwrap();
    let prompt = add(user_prompt("old")).event.seq;
    add(EventBody::PromptTaken { prompt });
    for _ in 0..30 {
        let prompt = add(user_prompt("earlier")).event.seq;
        add(EventBody::PromptTaken { prompt });
        add(text("m", &"a🌱".repeat(5000)));
    }
    let prompt = add(user_prompt("recent")).event.seq;
    add(EventBody::PromptTaken { prompt });
    for i in 0..135 {
        let id = format!("read-{i}");
        add(command("m", &id, "ls", None));
        add(typed_result(&id, CallOutput::Words { text: "a🌱".repeat(2000) }, false));
    }
    add(text("final", "the answer"));
    add(switched());
    let history = store.pending_history(&id).unwrap();
    assert!(history.len() > 2);
    assert_eq!(history.first(), Some(&HistoryItem::User { text: "recent".into() }));
    assert_eq!(history.last(), Some(&HistoryItem::Assistant { text: "the answer".into() }));
    let encoded = serde_json::to_string(&history).unwrap();
    assert!(encoded.len() <= 64 * 1024 && encoded.contains('…') && !encoded.contains("old"));
}

#[test]
fn recovering_history_keeps_the_reply_after_the_last_switch_and_excludes_dropped_and_pending_prompts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let add = |body| store.append(&id, None, &body, None, None, None).unwrap().event.seq;
    let prompt = add(user_prompt("plan"));
    add(EventBody::PromptTaken { prompt });
    add(switched());
    let prompt = add(user_prompt("review"));
    add(EventBody::PromptTaken { prompt });
    add(replied("keep the timeout", 1, 0.0));
    let prompt = add(user_prompt("dropped"));
    add(EventBody::PromptDropped { prompt });
    add(user_prompt("pending"));
    add(user_prompt("also waiting"));

    assert!(store.pending_history(&id).unwrap().is_empty());
    assert_eq!(
        store.recent_history(&id).unwrap(),
        [
            HistoryItem::User { text: "plan".into() },
            HistoryItem::User { text: "review".into() },
            HistoryItem::Assistant { text: "keep the timeout".into() }
        ]
    );
}
