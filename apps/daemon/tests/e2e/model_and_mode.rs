#![cfg(test)]

use std::path::PathBuf;

use protocol::capability::approvals::{ApprovalMode, Asks};
use protocol::capability::settings::Effort::{self, Medium};
use protocol::client::chat_controls::{ChatControlsClient, ModelPick};
use protocol::event::{EventBody, NoticeLevel};
use protocol::fixtures::{full_access, plan_mode};
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::Prompt;

use crate::support::{TestDaemon, approve_plan, assistant_text, wait_for_approval, wait_until};

fn agent_mode_changes(events: &[protocol::event::ChatEvent]) -> Vec<ApprovalMode> {
    events
        .iter()
        .filter_map(|e| match e.body {
            EventBody::AgentMode { mode, .. } => {
                assert!(e.run.is_some(), "the agent must report the change");
                Some(mode)
            }
            _ => None,
        })
        .collect()
}

fn last_args(daemon: &TestDaemon) -> String {
    std::fs::read_to_string(daemon.agent_state().join("last-args")).unwrap()
}

/// The first launch names what the agent's description gives a new chat.
#[test]
fn a_change_of_model_mode_and_effort_reaches_the_running_agent_and_the_next_launch() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace_planning(&client);
    let defaults = agents::claude::description().defaults(Some(&protocol::fixtures::claude_models()));
    assert_eq!(chat.agent.mode, plan_mode());
    assert_eq!(Some(&chat.agent.selection.model), defaults.model.as_ref());
    assert_eq!(Some(&chat.agent.selection.effort), defaults.effort.as_ref());
    client.chat_prompt(&chat.id, "tool:echo first > first.txt", None).unwrap();
    let approval = wait_for_approval(&client, &chat.id);
    crate::support::answer_approval(&client, &chat.id, &approval, protocol::fixtures::allow_once()).unwrap();
    let first = daemon.wait_for_turn_end(&client, &chat.id, 1);
    let (model, effort) = (defaults.model.unwrap(), defaults.effort.unwrap());
    let launched = format!("--model {} --effort {}", model.as_str(), effort.as_str().unwrap());
    assert!(last_args(&daemon).contains(&launched), "the description's: {}", last_args(&daemon));

    let pick = ModelPick {
        agent: AgentKind::Claude,
        model: ModelName::named("sonnet"),
        effort: Medium,
        speed: None,
        level_id: None,
    };
    client.send(|api: ChatControlsClient| api.choose_model(chat.id.clone(), pick)).wait().unwrap().unwrap();
    client
        .send(|api: ChatControlsClient| api.set_mode(chat.id.clone(), AgentKind::Claude, full_access()))
        .wait()
        .unwrap()
        .unwrap();
    let changed = test_hub::listed_chat(&client, &chat.id);
    assert_eq!(changed.agent.selection, chat.agent.selection);
    assert_eq!(changed.agent.mode, full_access());
    assert_eq!(changed.composer.selection.model, ModelName::named("sonnet"));

    client.chat_prompt(&chat.id, "tool:echo second > second.txt;effort", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    // The agent reports its new mode after taking it, so the report can come after the reply. It comes before what the
    // next turn says, though, so it's in the log by the turn's end.
    assert_eq!(agent_mode_changes(&events[first.len()..]), [full_access()], "reported by the agent, and only by it");
    let path = PathBuf::from(workspace.path.clone().unwrap());
    assert!(path.join("second.txt").exists());
    assert!(assistant_text(&events).ends_with("effort=medium"), "{}", assistant_text(&events));
    assert_eq!(events.iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count(), 1);
    assert_eq!(events.iter().filter(|e| matches!(e.body, EventBody::ApprovalRequested { .. })).count(), 1);
    let last_init = events.iter().rev().find_map(|e| match &e.body {
        EventBody::AgentInit { model, mode, .. } => Some((model.clone(), *mode)),
        _ => None,
    });
    assert_eq!(last_init, Some((Some("sonnet".to_string()), Some(full_access()))));

    drop(client);
    daemon.stop_hub();
    daemon.start_hub();
    let client = daemon.client();
    let kept = test_hub::listed_chat(&client, &chat.id);
    assert_eq!((kept.agent.mode, kept.agent.selection.effort), (full_access(), Medium));
    client.chat_prompt(&chat.id, "tool:echo third > third.txt;effort", None).unwrap();
    wait_until("the third file", || path.join("third.txt").exists());
    assert!(assistant_text(&daemon.wait_for_turn_end(&client, &chat.id, 3)).ends_with("effort=medium"));
    let args = last_args(&daemon);
    assert!(args.contains("--permission-mode bypassPermissions") && args.contains("--model sonnet"), "{args}");
    assert!(args.contains("--effort medium"), "{args}");
}

#[test]
fn prompts_the_running_agent_refuses_leave_its_model_and_effort_unchanged() {
    let daemon = TestDaemon::start();
    // Offer `not-a-model` in preflight so the hub forwards the switch to the running agent, which refuses it.
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    let models = serde_json::json!([
        {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default", "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
        {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus", "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
        {"value": "not-a-model", "resolvedModel": "not-a-model", "displayName": "Gone", "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
    ]);
    std::fs::write(daemon.agent_state().join("models.json"), models.to_string()).unwrap();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    crate::support::prompt_and_wait(&client, &chat.id, "keep-effort");
    let before = test_hub::listed_chat(&client, &chat.id);

    let original = before.agent.selection;
    assert_eq!(original.effort, Effort::Xhigh);
    let mut unknown = original.clone();
    unknown.model = ModelName::named("not-a-model");
    let mut ignored = original.clone();
    ignored.effort = Effort::Max;
    for (selection, reason) in [(unknown, "not found"), (ignored, "kept its effort at xhigh")] {
        let prompt = Prompt::new("say:never").with_selection(selection);
        let sent = client.chat_prompt_with(&chat.id, None, prompt).unwrap();
        wait_until("the agent to refuse the prompt", || {
            daemon
                .events(&chat.id)
                .iter()
                .any(|e| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == sent))
        });
        let events = daemon.events(&chat.id);
        let notice = events.iter().find_map(|event| match &event.body {
            EventBody::Notice { level: NoticeLevel::Error, message, .. } if event.seq > sent => Some(message),
            _ => None,
        });
        assert!(notice.is_some_and(|message| message.contains(reason)), "{notice:?}");
        assert_eq!(test_hub::listed_chat(&client, &chat.id).agent.selection, original);
    }
    client.chat_prompt(&chat.id, "say:still fine;effort", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    assert_eq!(events.iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count(), 1);
    let text = assistant_text(&events);
    assert!(!text.contains("never"));
    assert!(text.contains("still fine") && text.ends_with("effort=xhigh"), "the agent works on as it was: {text}");
}

#[test]
fn approving_a_plan_leaves_plan_mode_and_the_next_launch_agrees() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace_planning(&client);
    client.chat_prompt(&chat.id, "plan:Do the thing", None).unwrap();
    let approval = wait_for_approval(&client, &chat.id);
    let asked = daemon.events(&chat.id).into_iter().find_map(|e| match e.body {
        EventBody::ApprovalRequested { request, .. } => Some(request.asks),
        _ => None,
    });
    assert!(matches!(&asked, Some(Asks::Plan { plan, .. }) if plan == "Do the thing"), "{asked:?}");
    assert_eq!(test_hub::listed_chat(&client, &chat.id).agent.mode, plan_mode());

    approve_plan(&client, &chat.id, &approval);
    daemon.wait_for_turn_end(&client, &chat.id, 1);
    assert_eq!(test_hub::listed_chat(&client, &chat.id).agent.mode, full_access());

    drop(client);
    daemon.stop_hub();
    daemon.start_hub();
    let client = daemon.client();
    client.chat_prompt(&chat.id, "say:back", None).unwrap();
    assert!(assistant_text(&daemon.wait_for_turn_end(&client, &chat.id, 2)).contains("back"));
    let args = last_args(&daemon);
    assert!(args.contains("--permission-mode bypassPermissions"), "{args}");
}

/// The agent goes into plan mode once it's running, because the CLI leaves a plan for the mode it was entered from,
/// and a launch straight into plan mode would come back asking before every call.
#[test]
fn an_agent_that_starts_in_plan_mode_has_full_access_once_its_plan_is_approved() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace_planning(&client);
    client.chat_prompt(&chat.id, "plan:Make the file", None).unwrap();
    let approval = wait_for_approval(&client, &chat.id);
    let args = last_args(&daemon);
    assert!(args.contains("--permission-mode bypassPermissions"), "{args}");

    approve_plan(&client, &chat.id, &approval);
    daemon.wait_for_turn_end(&client, &chat.id, 1);
    client.chat_prompt(&chat.id, "tool:echo made > made.txt", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);

    assert!(PathBuf::from(workspace.path.unwrap()).join("made.txt").exists());
    assert_eq!(events.iter().filter(|e| matches!(e.body, EventBody::ApprovalRequested { .. })).count(), 1);
    assert_eq!(test_hub::listed_chat(&client, &chat.id).agent.mode, full_access());
}

#[test]
fn a_chat_with_no_mode_chosen_has_full_access() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);

    client.chat_prompt(&chat.id, "tool:echo made > made.txt", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);

    assert!(PathBuf::from(workspace.path.unwrap()).join("made.txt").exists());
    assert!(!events.iter().any(|e| matches!(e.body, EventBody::ApprovalRequested { .. })));
    let args = last_args(&daemon);
    assert!(args.contains("--permission-mode bypassPermissions"), "{args}");
}
