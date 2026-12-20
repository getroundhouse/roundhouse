//! The worker sends a change of model as a report but the end of a turn as an event. They must arrive in order.

use protocol::capability::settings::Settings;
use protocol::event::{EventBody, TokenUsage};
use protocol::model::{AgentKind, ModelName};
use serde_json::json;

use crate::support::{TestDaemon, git, wait_for_turn_end};

#[test]
fn a_codex_reroute_reaches_the_chat_and_a_client_reading_only_the_finished_turn() {
    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let mut daemon = TestDaemon::prepared_with(vec![(agents::ENV_CODEX_BIN, program)]);
    daemon.env.set("NATIVE_STANDIN_DIR", daemon.repo().to_string_lossy().as_ref());
    daemon.start_hub();
    let client = daemon.client();
    let from = ModelName::named("gpt-6-luna");
    let to = ModelName::named("gpt-6.2-sol");
    let counts = json!({"inputTokens":120,"cachedInputTokens":80,"cacheWriteInputTokens":10,
        "outputTokens":9,"reasoningOutputTokens":4,"totalTokens":129});
    let model =
        json!({"model":from,"displayName":"Luna","isDefault":true,"hidden":false,"supportedReasoningEfforts":[]});
    let script = json!([
        {"on":"model/list","actions":[{"result":{"data":[model],"nextCursor":null}}]},
        {"on":"turn/start","actions":[
            {"result":{"turn":{"id":"turn"}}},
            {"method":"turn/started","params":{"threadId":"thread","turn":{"id":"turn","status":"inProgress"}}},
            {"method":"item/completed","params":{"threadId":"thread","turnId":"turn",
                "item":{"type":"agentMessage","id":"first","text":"I'll check the guide."}}},
            {"method":"model/rerouted","params":{"threadId":"thread","turnId":"turn",
                "fromModel":from,"toModel":to,"reason":"highRiskCyberActivity"}},
            {"method":"item/completed","params":{"threadId":"thread","turnId":"turn",
                "item":{"type":"agentMessage","id":"message","text":"Done"}}},
            {"method":"thread/tokenUsage/updated","params":{"threadId":"thread","turnId":"turn",
                "tokenUsage":{"last":counts,"total":counts,"modelContextWindow":258_400}}},
            {"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"completed"}}}
        ]}
    ]);
    std::fs::write(daemon.repo().join("native-script.json"), script.to_string()).unwrap();
    git(&daemon.repo(), &["add", "native-script.json"]);
    git(&daemon.repo(), &["commit", "-qm", "Codex script for discovery and the first request"]);

    let repo = test_hub::add_checkout(&client, &daemon.repo());
    let workspace = test_hub::create_workspace(&client, &repo.id).unwrap();
    let session = client.session_create(&workspace.id, AgentKind::Codex, Settings::default(), None).unwrap();
    client.session_prompt(&session.id, "read the project", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    let reports: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.body {
            EventBody::ModelRerouted(route) => Some(route),
            _ => None,
        })
        .collect();
    let [route] = reports.as_slice() else { panic!("expected one reroute, got {reports:?}") };
    assert_eq!(route.from, from);
    assert_eq!(route.to, to);
    assert_eq!(route.after_models, 1);
    assert!(route.after_ms.is_some());
    let end = events.iter().find(|event| matches!(event.body, EventBody::TurnEnded { .. })).unwrap();
    drop(client);

    let (page, _) = daemon.client().session_read(&session.id, end.seq, 1, false).unwrap();
    let EventBody::TurnEnded { models, reroutes, tokens, .. } = &page[0].body else { panic!("expected the card") };
    assert_eq!(reroutes.as_slice(), std::slice::from_ref(*route));
    assert_eq!(models, &[from, to]);
    assert_eq!(
        *tokens,
        Some(TokenUsage { input_tokens: 30, cache_read_tokens: 80, cache_write_tokens: 10, output_tokens: 9 })
    );
}
