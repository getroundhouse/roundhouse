#![cfg(test)]

use protocol::dialing::ClientProtocol::{self, V6, V7};
use protocol::event::{AgentTask, EventBody, SessionEvent, TaskKind, TaskTool};
use protocol::fixtures::{events, tool_server};
use protocol::model::SessionStatus;

use super::application::Local;

#[test]
fn log_and_attach_name_tools_in_text_and_only_the_raw_log_includes_the_original_line() {
    let local = Local::new();
    let project = local.hub.project("example");
    let workspace = local.hub.workspace(&project, "parser");
    local.hub.tool_servers().add_to(&tool_server("alpha"), &project);
    let chat = local.hub.chat(&workspace, SessionStatus::Idle, vec![events::text("m1", "Earlier")]);
    let mut task = AgentTask::new("lookup", TaskKind::Command);
    task.tool = Some(TaskTool { server: "Docs_alpha".into(), tool: "find_pages".into() });
    let body = EventBody::AgentTasks { tasks: vec![task], stopped: vec![] };
    let raw = r#"{"tool":"find_pages"}"#;
    let store = local.hub.hub().store();
    let mut lookup = store.append(&chat, None, &body, Some(raw), None, None).unwrap().event;
    let done = store.append(&chat, None, &events::text("m2", "Done"), None, None, None).unwrap().event;
    let line = |event: &SessionEvent| format!("{}\n", serde_json::to_string(event).unwrap());
    let attached = line(&lookup) + &line(&done);
    lookup.raw = Some(raw.into());
    let log = line(&lookup);
    let named = "[2] running in the background: Docs alpha: Find pages\n[3] Done\n";
    let id = chat.as_str();

    client_dial::block_on(async {
        for (offer, selected) in [(ClientProtocol::SUPPORTED, &[V7, V6][..]), (&[V6], &[V6])] {
            let endpoint = local.bind(offer).await;
            let raw = ["log", id, "--from", "2", "--limit", "1", "--raw"];
            let json = ["attach", id, "--from", "2", "--until-idle", "--json"];

            assert_eq!(local.run(&endpoint, &raw, selected).await, log);
            assert_eq!(local.run(&endpoint, &json, selected).await, attached);
            assert_eq!(local.run(&endpoint, &["log", id, "--from", "2"], selected).await, named);
            assert_eq!(local.run(&endpoint, &["attach", id, "--from", "2", "--until-idle"], selected).await, named);
            endpoint.close().await;
        }
    })
    .unwrap();
}
