use protocol::capability::conversation::HistoryFormat;
use protocol::client::switches::Switch;
use protocol::event::EventBody;
use protocol::event::titles::{ChatTitleCheck, Outcome, Reason, Transition};
use protocol::fixtures::events::replied;
use protocol::model::{AgentDescription, AgentKind, Seq, Title, TitleSource};
use protocol::model_scale::ModelChoice;
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::one_off::{CheckTitle, TitleReply};
use providers::WorkerEnvironment;
use test_worker::WorkerAnswer;

use super::titling::Named;
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, first_reply, hub_with_environment, sends, the_agent_says};
use crate::hub::tests::described;
use crate::store::Schedule;
use crate::store::titles::decisions::{Attempt, ChatProposal};
use crate::store::titles::updates::ChatInput;

impl Named {
    fn selection(&self) -> ModelSelection {
        self.hub.store.chat_selection(&self.chat.id).unwrap()
    }

    async fn pending_check(&self) -> (Seq, ChatInput) {
        self.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
        let store = &self.hub.store;
        let end = store.reply_seq(&self.chat.id);
        let input = store.chat_title_input(&self.chat.id, self.selection().agent, end).unwrap().unwrap();
        (end, input)
    }

    fn apply(&self, end: Seq, input: &ChatInput) -> Reason {
        let selection = self.selection();
        let mut event = ChatTitleCheck::new(selection.agent, self.chat.title_source, Some(end));
        input.record(&mut event, &selection);
        let call = Attempt {
            evidence: event,
            reply: Ok(ChatProposal {
                title: Some(Title::typed("Sign-in link expiry").unwrap()),
                transition: Transition::Refine,
                context: input.task.clone(),
            }),
        };
        let mut owner = Schedule::new(self.chat.id.clone());
        self.hub.store.apply_chat_title(&mut owner, None, false, call).unwrap();
        let answer = self.checks().pop().unwrap();
        assert_eq!(answer.check.outcome, Outcome::Superseded);
        assert!(answer.context.is_none());
        answer.check.reason.unwrap()
    }

    fn checks(&self) -> Vec<ChatTitleCheck> {
        self.title_events().into_iter().filter(|(_, check)| check.turn_seq.is_some()).map(|(_, check)| check).collect()
    }

    async fn finish(&self, request: &str, response: &str) {
        let chat = &self.chat.id;
        let prompt = sends(&self.hub, chat, Prompt::new(request)).await;
        if self.chat(chat).title_source != TitleSource::ByHand {
            self.generated(chat).await;
        }
        let ended = replied(response, 1, 0.0);
        the_agent_says(&self.hub, &self.asked, chat, [EventBody::PromptTaken { prompt }, ended]).await;
    }
}

#[tokio::test]
async fn each_finished_turn_checks_the_chat_and_keeps_the_goal_even_when_the_title_stays() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.updates("Fix sign-in", |call: &CheckTitle| {
        let focus = if call.context.contains("request 2") { "New link" } else { "Email" };
        let title =
            serde_json::json!({"chat":"Sign-in link expiry","goal":"Repair sign-in","focus":focus,"transition":"same"})
                .to_string();
        Some(WorkerAnswer::Now(Ok(TitleReply { title })))
    });
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let id = &named.chat.id;
    let mut turns = Vec::new();
    let mut prior_seq = None;
    for i in 1..=7 {
        named.finish(&format!("request {i}"), &format!("reply {i}")).await;
        let end = named.hub.store.reply_seq(id);
        turns.push(end);
        let done = || named.checks().len() == i;
        waiting::task::until(TIMEOUT, "the hub to save the answer", done).await;
        let calls = named.later_calls();
        assert_eq!(calls.len(), i);
        let last = calls.last().unwrap();
        assert_eq!(last.instructions, super::super::answers::CHAT.trim());
        assert_eq!(last.selection.agent, AgentKind::Claude);
        let context: serde_json::Value = serde_json::from_str(&last.context).unwrap();
        assert_eq!(context["turns"].as_array().unwrap().len(), i.min(5));
        assert_eq!(context["turns"][0].as_object().unwrap().len(), 2);
        let (seq, check) = named.title_events().pop().unwrap();
        assert_eq!(check.check.outcome, if i == 1 { Outcome::Changed } else { Outcome::Kept });
        assert_eq!(check.check.selection.as_ref(), Some(&last.selection));
        assert_eq!(check.turn_seq, Some(end));
        assert_eq!(check.input_turn_seqs, turns[i.saturating_sub(5)..]);
        assert_eq!(check.prior_summary_seq, prior_seq.or_else(|| Some(named.title_events()[0].0)));
        prior_seq = Some(seq);
        assert!(context.get("prior_summary_seq").is_none());
        assert!(!serde_json::to_string(&check).unwrap().contains("reply "));
        assert_eq!(context["turns"][0]["user"], format!("request {}", i.saturating_sub(4).max(1)));
        assert_eq!(context["turns"][i.min(5) - 1]["assistant"], format!("reply {i}"));
        assert_eq!(context["responsibility"], "Fix sign-in");
        if i > 1 {
            assert_eq!(context["goal"], "Repair sign-in");
            assert_eq!(context["current"], "Sign-in link expiry");
        }
    }
    assert_eq!(named.chat(id).title.as_deref(), Some("Sign-in link expiry"));
    let history = named.checks();
    assert_eq!(history[0].context.as_ref().unwrap().focus.as_deref(), Some("Email"));
    assert_eq!(history[1].context.as_ref().unwrap().focus.as_deref(), Some("New link"));
    workspace_context(&named).await;
}

#[tokio::test]
async fn switching_back_uses_the_intervening_agents_summary_and_keeps_each_checks_author() {
    use AgentKind::{Claude, Codex};

    let dir = tempfile::tempdir().unwrap();
    let mut claude = described();
    claude.capabilities.conversation.handoff = Some(HistoryFormat::Messages);
    let codex = AgentDescription { kind: Codex, name: "Codex".into(), ..claude.clone() };
    let (hub, asked) = hub_with_environment(dir.path(), WorkerEnvironment::HUB_MACHINE, vec![claude, codex]);
    let (made, chat) = a_chat(&hub).await;
    let named = Named { hub, asked, made, chat };
    let store = &named.hub.store;
    let selection = named.selection();
    let mut prefs = store.model_preferences().unwrap();
    prefs.custom = true;
    prefs.levels[0].choices = [Claude, Codex]
        .map(|agent| ModelChoice { agent, model: selection.model.clone(), effort: selection.effort.clone() })
        .into();
    store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap();
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    named.updates("CSV export", |call: &CheckTitle| {
        let focus = if call.selection.agent == Codex { "Implemented" } else { "Planned" };
        let title = serde_json::json!({"chat":null,"goal":"Export CSV","focus":focus,"transition":"same"}).to_string();
        Some(WorkerAnswer::Now(Ok(TitleReply { title })))
    });

    let id = &named.chat.id;
    let counts = |agent| store.workspace_title_input(&named.made.id, agent).unwrap().unwrap().counts();
    let mut turns = Vec::new();
    let mut prior_seq = None;
    for (agent, task, prior) in
        [(Claude, "Plan", None), (Codex, "Build", Some("Planned")), (Claude, "Review", Some("Implemented"))]
    {
        let choice = ModelSelection { agent, ..selection.clone() };
        let prompt = sends(&named.hub, id, Prompt::new(task).with_selection(choice)).await;
        the_agent_says(&named.hub, &named.asked, id, [EventBody::PromptTaken { prompt }]).await;
        named.generated(id).await;
        assert_eq!(counts(Claude), (1, u64::from(turns.is_empty())));
        assert_eq!(counts(Codex), (1, 0));
        the_agent_says(&named.hub, &named.asked, id, [replied("Done", 1, 0.0)]).await;
        turns.push(named.hub.store.reply_seq(id));
        waiting::task::until(TIMEOUT, "the title check", || named.checks().len() == turns.len()).await;
        let (seq, check) = named.title_events().pop().unwrap();
        assert_eq!(check.check.outcome, Outcome::Kept, "{check:?}");
        assert_eq!(check.input_turn_seqs, turns);
        assert_eq!(check.prior_summary_seq, prior_seq.or_else(|| Some(named.title_events()[0].0)));
        prior_seq = Some(seq);
        let call = named.later_calls().pop().unwrap();
        assert_eq!(call.selection.agent, agent);
        let context: serde_json::Value = serde_json::from_str(&call.context).unwrap();
        assert_eq!(context["focus"].as_str(), prior);
        assert_eq!(counts(agent), (1, 1));
    }
    assert_eq!(named.checks().iter().map(|check| check.agent).collect::<Vec<_>>(), [Claude, Codex, Claude]);
}

async fn workspace_context(named: &Named) {
    let workspace = &named.made.id;
    let store = &named.hub.store;
    let input = store.workspace_title_input(workspace, AgentKind::Claude).unwrap().unwrap();
    assert!(serde_json::to_string(&input).unwrap().contains("Repair sign-in"));
    let other = store.workspace_title_input(workspace, AgentKind::Codex).unwrap().unwrap();
    let json = serde_json::to_string(&other).unwrap();
    assert!(json.contains("Sign-in link expiry"));
    assert!(!json.contains("Repair sign-in"));
    assert!(!json.contains("reply"));
    named.rename_workspace("Fix sign-in").await;
    let proposed = Title::typed("A different title").unwrap();
    let mut owner = Schedule::new(named.chat.id.clone());
    let call = Attempt { evidence: Some((named.selection(), input)), reply: Ok(Some(proposed)) };
    store.apply_workspace_title(&mut owner, workspace, 1, 1, call).unwrap();
    let entries = store.read_events(&named.chat.id, Seq::FIRST, u32::MAX, u64::MAX, false).unwrap();
    let EventBody::WorkspaceTitleChecked(check) = &entries.last().unwrap().body else { panic!() };
    assert_eq!(check.check.outcome, Outcome::Superseded);
    assert_eq!(named.workspace().title_source, TitleSource::ByHand);
}

#[tokio::test]
async fn a_new_turn_can_get_a_title_while_the_previous_check_is_unanswered() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let worker = named.asked.worker(&named.made.id);
    named.updates("Fix sign-in", |_| Some(WorkerAnswer::Later(tokio::sync::oneshot::channel().1)));
    named.finish("Fix sign-in", "The links expire too early").await;
    waiting::task::until(TIMEOUT, "the first check", || !named.later_calls().is_empty()).await;
    worker.on(|_: &CheckTitle| {
        let title = r#"{"chat":"Export CSV","goal":"Export CSV","focus":null,"transition":"new"}"#.into();
        Some(WorkerAnswer::Now(Ok(TitleReply { title })))
    });
    named.finish("Now export CSV", "Done").await;
    waiting::task::until(TIMEOUT, "the newer title", || {
        named.chat(&named.chat.id).title.as_deref() == Some("Export CSV")
    })
    .await;
    let checks = named.checks();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].check.outcome, Outcome::Superseded);
    assert_eq!(checks[0].check.reason, Some(Reason::NewTurn));
    assert!(checks[0].check.selection.is_some());
    assert_eq!(checks[1].check.outcome, Outcome::Changed);
}

#[tokio::test]
async fn a_pending_check_cannot_replace_a_generated_title_saved_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers("Fix sign-in");
    named.finish("Fix sign-in", "The links expire too early").await;
    let id = &named.chat.id;
    let store = &named.hub.store;
    let agent = named.selection().agent;
    assert_eq!(store.chat_title_input(id, agent, named.hub.store.reply_seq(id)).unwrap().err(), Some(Reason::Disabled));
    assert!(named.later_calls().is_empty());
    let (end, input) = named.pending_check().await;

    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, false).await;
    assert_eq!(named.apply(end, &input), Reason::Disabled);
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    named.rename_chat("Fix sign-in").await;
    assert_eq!(named.apply(end, &input), Reason::Manual);
    assert_eq!(named.chat(id).title_source, TitleSource::ByHand);
    assert!(store.workspace_title_input(&named.made.id, agent).unwrap().is_none());
}

#[tokio::test]
async fn the_next_prompt_invalidates_an_answer_even_before_the_next_turn_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers("Fix sign-in");
    named.finish("Fix sign-in", "The links expire too early").await;
    let id = &named.chat.id;
    let (end, input) = named.pending_check().await;
    named.prompt(id, Prompt::new("Move on to CSV export")).await;
    assert_eq!(named.apply(end, &input), Reason::NewPrompt);
    assert_eq!(named.chat(id).title.as_deref(), Some("Fix sign-in"));
    assert!(named.later_calls().is_empty());
}

#[tokio::test]
async fn a_check_that_saw_only_a_first_line_leaves_a_generated_title_with_the_same_words() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    let answer = named.hold();
    let id = &named.chat.id;
    let prompt = sends(&named.hub, id, Prompt::new("Fix sign-in")).await;
    named.asked_for(1).await;
    let ended = replied("The links expire too early", 1, 0.0);
    the_agent_says(&named.hub, &named.asked, id, [EventBody::PromptTaken { prompt }, ended]).await;
    let (end, input) = named.pending_check().await;
    assert_eq!(named.chat(id).title_source, TitleSource::FirstLine);
    answer(first_reply("Fix sign-in"));
    named.generated(id).await;
    assert_eq!(named.apply(end, &input), Reason::TitleChanged);
    assert_eq!(named.chat(id).title.as_deref(), Some("Fix sign-in"));
    assert!(named.hub.store.chat_title_input(id, named.selection().agent, end).unwrap().is_ok());
}

#[tokio::test]
async fn a_bad_answer_preserves_the_last_summary_and_a_manual_title_skips_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let worker = named.asked.worker(&named.made.id);
    named.updates("Sign-in", |_: &CheckTitle| {
        let title = r#"{"chat":null,"goal":"Restore sign-in","focus":"Email","transition":"same"}"#.into();
        Some(WorkerAnswer::Now(Ok(TitleReply { title })))
    });
    named.finish("Check email", "Sent a link").await;
    waiting::task::until(TIMEOUT, "the first check", || named.checks().len() == 1).await;
    worker.on(|_: &CheckTitle| Some(WorkerAnswer::Now(Ok(TitleReply { title: "private malformed response".into() }))));
    named.finish("Test it", "The link works").await;
    waiting::task::until(TIMEOUT, "the failure", || named.checks().len() == 2).await;
    let first = named.title_events()[1].0;
    let failed = named.checks().pop().unwrap();
    assert_eq!(failed.prior_summary_seq, Some(first));
    assert_eq!(failed.check.outcome, Outcome::Failed);
    assert_eq!(failed.check.reason, Some(Reason::InvalidReply));
    assert!(failed.context.is_none());
    assert!(!serde_json::to_string(&failed).unwrap().contains("private"));
    let chat = named.chat(&named.chat.id);
    let input = named
        .hub
        .store
        .chat_title_input(&chat.id, named.selection().agent, named.hub.store.reply_seq(&chat.id))
        .unwrap()
        .unwrap();
    assert_eq!(input.task.goal.as_deref(), Some("Restore sign-in"));
    assert_eq!(input.prior_summary_seq, Some(first));
    assert_eq!(chat.title.as_deref(), Some("Sign-in"));
    named.rename_chat("Keep my title").await;
    named.finish("Check another link", "It works").await;
    waiting::task::until(TIMEOUT, "the skip", || named.checks().len() == 3).await;
    let skipped = named.checks().pop().unwrap();
    assert_eq!(skipped.check.outcome, Outcome::Skipped);
    assert_eq!(skipped.check.reason, Some(Reason::Manual));
    assert!(skipped.check.selection.is_none());
    assert_eq!(named.later_calls().len(), 2);
}

#[tokio::test]
async fn a_timeout_records_the_model_and_turn_once_without_a_title_or_summary_change() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    named.updates("Sign-in", |_| Some(WorkerAnswer::Later(tokio::sync::oneshot::channel().1)));
    named.finish("Investigate sign-in", "Checking email").await;
    waiting::task::until(TIMEOUT, "the check to start", || !named.later_calls().is_empty()).await;
    tokio::time::pause();
    tokio::time::advance(super::super::checking::CHECK.work + std::time::Duration::from_secs(1)).await;
    tokio::time::resume();
    waiting::task::until(TIMEOUT, "the timeout", || !named.checks().is_empty()).await;
    let checks = named.checks();
    assert_eq!(checks.len(), 1);
    let timed_out = &checks[0];
    assert_eq!(timed_out.check.reason, Some(Reason::TimedOut));
    assert_eq!(timed_out.check.outcome, Outcome::Failed);
    assert!(timed_out.check.selection.is_some());
    assert!(timed_out.context.is_none());
    let chat = named.chat(&named.chat.id);
    assert_eq!(timed_out.input_turn_seqs, [named.hub.store.reply_seq(&chat.id)]);
    assert_eq!(chat.title.as_deref(), Some("Sign-in"));
}

#[tokio::test]
async fn a_missing_level_one_model_records_a_skip_without_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    let store = &named.hub.store;
    let mut prefs = store.model_preferences().unwrap();
    prefs.custom = true;
    let agent = named.selection().agent;
    prefs.levels[0].choices.retain(|choice| choice.agent != agent);
    store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap();
    let prompt = sends(&named.hub, &named.chat.id, Prompt::new("Investigate sign-in")).await;
    waiting::task::until(TIMEOUT, "the initial skip", || !named.title_events().is_empty()).await;
    let initial = named.title_events().remove(0).1;
    assert_eq!(initial.turn_seq, None);
    assert_eq!(initial.check.reason, Some(Reason::NoModel));
    assert_eq!(named.chat(&named.chat.id).title_source, TitleSource::FirstLine);
    assert!(named.calls().is_empty());
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let ended = replied("Checking email", 1, 0.0);
    the_agent_says(&named.hub, &named.asked, &named.chat.id, [EventBody::PromptTaken { prompt }, ended]).await;
    waiting::task::until(TIMEOUT, "the skip", || !named.checks().is_empty()).await;
    let skipped = named.checks().pop().unwrap();
    assert_eq!(skipped.check.outcome, Outcome::Skipped);
    assert_eq!(skipped.check.reason, Some(Reason::NoModel));
    assert!(skipped.check.selection.is_none());
    assert!(named.later_calls().is_empty());
}
