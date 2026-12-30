use hub_scheduling::testing::submission;
use protocol::capability::calls::CallOutput;
use protocol::capability::conversation::{HistoryFormat, HistoryItem};
use protocol::event::EventBody;
use protocol::fixtures::events::{command, replied, taken, text, typed_result, user_prompt};
use protocol::model::{AgentKind, ChatId, RunId, Seq};

use crate::scheduling::Timing;
use crate::store::tests::store_with_chat;
use crate::store::{Places, Schedule};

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
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, Some(RunId::new(1)), &body).unwrap().event;
    let dropped = add(user_prompt("dropped"));
    add(EventBody::PromptDropped { prompt: dropped.seq });
    add(taken(dropped.seq));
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
    assert_eq!(text, &format!("[prompt {}]\ncheck", prompt.get()));
    assert!(input.contains("ls") && output.contains("notes"));
    assert_eq!(answer, "found it");
    assert!(!serde_json::to_string(&history).unwrap().contains("private raw"));
    let page = Places { subagent: None, from: end.place, through: None };
    let (events, _) = store.read_places(&id, page, 1, u64::MAX, false).unwrap();
    assert_eq!(events[0].answered_by, Some(AgentKind::Claude));
}

#[test]
fn the_agents_proposed_plan_is_shared_without_approval_details_or_a_subagents_plan() {
    use protocol::fixtures::{approval_request, cancelled, plan, to_run};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap();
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
        [user(prompt, "plan"), HistoryItem::Assistant { text: "Proposed plan\n\nKeep the timeout.".into() }]
    );
}

#[test]
fn tools_and_progress_cannot_displace_an_early_decision_or_shorten_a_reply_that_fits() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let keep = add(user_prompt("Keep the timeout."));
    add(taken(keep));
    let answer = "a🌱".repeat(5000);
    add(replied(&answer, 1, 0.0));
    let check = add(user_prompt("Check it."));
    add(taken(check));
    for i in 0..135 {
        let call = format!("read-{i}");
        add(text("m", "working"));
        add(command("m", &call, &format!("ls {i}"), None));
        add(typed_result(&call, CallOutput::Words { text: "a🌱".repeat(2000) }, false));
    }
    add(text("final", "the answer"));
    add(replied("the answer", 1, 0.0));
    add(switched());
    let history = store.pending_history(&id).unwrap();
    let [first, reply, next, tools @ .., last] = history.as_slice() else { panic!("missing conversation") };
    assert_eq!(first, &user(keep, "Keep the timeout."));
    assert_eq!(reply, &assistant(&answer));
    assert_eq!(next, &user(check, "Check it."));
    assert_eq!(last, &assistant("the answer"));
    assert!(tools.iter().all(|item| matches!(item, HistoryItem::Tool { .. })));
    assert!(matches!(tools.last(), Some(HistoryItem::Tool { input, output, .. })
        if input.contains("ls 134") && output.ends_with('…')));
    assert!(serde_json::to_vec(&history).unwrap().len() <= 64 * 1024);
}

fn user(at: Seq, text: &str) -> HistoryItem {
    HistoryItem::User { text: format!("[prompt {}]\n{text}", at.get()) }
}

fn assistant(text: &str) -> HistoryItem {
    HistoryItem::Assistant { text: text.into() }
}

#[test]
fn the_cut_includes_the_chosen_reply_and_excludes_an_answer_typed_earlier_but_taken_later() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::model::QuestionReply;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let plan = add(user_prompt("Plan it."));
    add(taken(plan));
    let open = crate::store::tests::ask_question(&store, "a");
    let answer = QuestionAnswer { typed: Some("On main".into()), picked: vec![] };
    let reply = QuestionReply { by: None, answers: vec![answer] };
    let told = |_: &_, _: &_| "Which branch? On main".into();
    store.reply_to_question(&mut Schedule::new(id.clone()), &open.question_id, reply, "m".into(), told).unwrap();
    let answer = store.submitted(&id, &"m".into()).unwrap().unwrap().at.unwrap();
    let end = add(replied("Ready.", 1, 0.0));
    add(taken(answer));
    let call = add(command("m", "read", "ls", None));
    add(typed_result("read", CallOutput::Words { text: "later".into() }, false));
    add(replied("Done.", 1, 0.0));

    assert_eq!(store.history_through(&id, Some(end)).unwrap(), [user(plan, "Plan it."), assistant("Ready.")]);
    assert_eq!(
        store.history_through(&id, Some(call)).unwrap(),
        [user(plan, "Plan it."), assistant("Ready."), user(answer, "Which branch? On main")]
    );
    let full = store.history_through(&id, None).unwrap();
    assert!(matches!(full.as_slice(), [_, _, _, HistoryItem::Tool { .. }, answer] if answer == &assistant("Done.")));
}

#[test]
fn a_proposal_reply_carries_the_written_answer_and_note_from_the_revision_delivered() {
    use protocol::fixtures::proposal;
    use protocol::model::{ProposalPart, ProposalResponse, Response, RevisionNumber};

    use crate::store::{AnswerToKeep, NewRevision};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let original = proposal("p");
    let id = &original.chat_id;
    store.insert_proposal(&original, &"k".into()).unwrap();
    let answer = Response::Replied(ProposalResponse {
        by: None,
        answers: vec![ProposalPart::Written { text: "Keep it on disk.".into() }],
        note: "Read it lazily.".into(),
        at_ms: 1,
    });
    let keep = AnswerToKeep {
        revision: RevisionNumber::FIRST,
        response: &answer,
        request: &"r".into(),
        message: "m".into(),
        told: |_, _| "I answered Search.".into(),
    };
    store.answer_proposal(&mut Schedule::new(id.clone()), &original.id, keep).unwrap();
    let prompt = store.submitted(id, &"m".into()).unwrap().unwrap().at.unwrap();
    let at = store.append(id, None, &taken(prompt)).unwrap().event.seq;
    let later = NewRevision {
        changed: "Revised".into(),
        call: None,
        proposed: original.current.proposed,
        made_at_ms: 2,
        images: Vec::new(),
    };
    store.revise_proposal(&original.id, &later, &"next".into()).unwrap();
    assert!(store.history_through(id, Some(prompt)).unwrap().is_empty());
    assert_eq!(
        store.history_through(id, Some(at)).unwrap(),
        [user(prompt, "I answered Search.\n\nIndex\nKeep it on disk.\n\nNote\nRead it lazily.")]
    );
}

#[test]
fn a_failed_request_and_background_notification_do_not_become_conversation() {
    use protocol::event::TurnOutcome;
    use protocol::model::{FollowNews, PromptFrom};
    use protocol::prompt::Prompt;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let from = PromptFrom::Follow { follow: "f".into(), news: FollowNews::TimedOut { pull_requests: vec![] } };
    add(taken(add(EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("news"), from })));
    let finish = add(user_prompt("finish"));
    add(taken(finish));
    add(text("work", "checking"));
    let mut failed = replied("provider error", 1, 0.0);
    let EventBody::TurnEnded { outcome, request_failed, .. } = &mut failed else { unreachable!() };
    *outcome = TurnOutcome::Error;
    *request_failed = true;
    add(failed);
    assert_eq!(store.history_through(&id, None).unwrap(), [user(finish, "finish")]);
}

#[test]
fn many_short_exchanges_fit_and_an_oversized_exchange_keeps_the_latest_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    for _ in 0..90 {
        add(taken(add(user_prompt("go"))));
        add(replied("done", 1, 0.0));
    }
    assert_eq!(store.history_through(&id, None).unwrap().len(), 180);
    let latest = add(user_prompt("latest"));
    add(taken(latest));
    add(replied(&"a🌱".repeat(20000), 1, 0.0));
    let history = store.history_through(&id, None).unwrap();
    assert_eq!(history[history.len() - 2], user(latest, "latest"));
    assert!(matches!(history.last(), Some(HistoryItem::Assistant {text}) if text.ends_with('…')));
    assert!(serde_json::to_vec(&history).unwrap().len() <= 64 * 1024);
}

#[test]
fn an_unfinished_turn_keeps_only_its_last_visible_words_and_never_pairs_a_call_across_turns() {
    use protocol::fixtures::events::within;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let check = add(user_prompt("check"));
    add(taken(check));
    add(command("m", "read", "ls", None));
    add(replied("finished", 1, 0.0));
    let ask = add(user_prompt("next"));
    add(taken(ask));
    add(typed_result("read", CallOutput::Words { text: "unrelated".into() }, false));
    add(text("first", "progress"));
    add(text("last", "checking the timeout"));
    add(within("child", text("other", "subagent message")));

    assert_eq!(
        store.history_through(&id, None).unwrap(),
        [user(check, "check"), assistant("finished"), user(ask, "next"), assistant("checking the timeout")]
    );
}

#[test]
fn recovering_history_keeps_the_reply_after_the_last_switch_and_excludes_dropped_and_pending_prompts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let plan = add(user_prompt("plan"));
    add(taken(plan));
    add(switched());
    let review = add(user_prompt("review"));
    add(taken(review));
    add(replied("keep the timeout", 1, 0.0));
    let prompt = add(user_prompt("dropped"));
    add(EventBody::PromptDropped { prompt });
    store.submit_prompt(&mut Schedule::new(id.clone()), &submission("pending", Timing::Now)).unwrap();

    assert!(store.pending_history(&id).unwrap().is_empty());
    assert_eq!(
        store.history_through(&id, None).unwrap(),
        [user(plan, "plan"), user(review, "review"), HistoryItem::Assistant { text: "keep the timeout".into() }]
    );
}

#[test]
fn an_older_chats_prompts_with_no_outcome_stay_in_its_history_beside_the_schedulers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let before = add(user_prompt("from before"));
    add(replied("Done.", 1, 0.0));
    let older = [user(before, "from before"), assistant("Done.")];
    assert_eq!(store.history_through(&id, None).unwrap(), older);

    for (prompt, timing) in [("sent", Timing::Now), ("queued", Timing::Later)] {
        store.submit_prompt(&mut Schedule::new(id.clone()), &submission(prompt, timing)).unwrap();
        assert_eq!(store.history_through(&id, None).unwrap(), older, "{prompt}");
    }
}

#[test]
fn handoff_uses_only_the_recorded_return_even_when_a_later_call_reuses_the_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let check = add(user_prompt("check"));
    add(taken(check));
    add(command("m", "same", "pwd", None));
    let call = add(command("m", "linked", "ls", None));
    let first = add(typed_result("linked", CallOutput::Words { text: "original".into() }, false));
    add(command("m", "linked", "another", None));
    add(typed_result("linked", CallOutput::Words { text: "duplicate".into() }, false));
    add(command("m", "same", "ambiguous", None));
    add(typed_result("same", CallOutput::Words { text: "unrelated".into() }, false));

    assert_eq!(store.history_through(&id, Some(call)).unwrap(), [user(check, "check")]);
    let history = store.history_through(&id, None).unwrap();
    assert_eq!(history, store.history_through(&id, Some(first)).unwrap());
    assert!(matches!(history.as_slice(), [_,HistoryItem::Tool { input,output,.. }]
        if input.contains("ls") && output.contains("original")));
}

#[test]
fn repeated_words_keep_their_own_references_without_replaying_conversation_mode() {
    use protocol::prompt::{Prompt, PromptFrom};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let add = |body| store.append(&id, None, &body).unwrap().event.seq;
    let first = add(EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::new("here").said_out_loud(),
        from: PromptFrom::Person,
    });
    let from = PromptFrom::Chat { chat: "author".into() };
    let next = add(EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("here"), from: from.clone() });
    let cut = add(taken(next));
    add(taken(first));

    let other = HistoryItem::User { text: format!("{}\nhere", from.agent_context(next)) };
    assert_eq!(store.history_through(&id, Some(cut)).unwrap(), std::slice::from_ref(&other));
    assert_eq!(store.history_through(&id, None).unwrap(), [other, user(first, "here")]);
}
