use std::path::Path;
use std::sync::Arc;

use agents::{AgentOptions, AgentOutput, AgentProcess};
use protocol::capability::Control;
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::{MAX_FORM_BYTES, ServerAnswer, ServerWants};
use protocol::event::{About, EventBody};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::process::{script, spec, until_exit};

fn form(id: &str) -> Value {
    json!({"type":"control_request","request_id":id,"request":{
        "subtype":"elicitation","mcp_server_name":"reports","mode":"form","message":"Export?",
        "requested_schema":{"type":"object","properties":{
            "format":{"type":"string","enum":["pdf","csv"]},"copy":{"type":"boolean"}
        },"required":["format"]},"property_order":["format","copy"]
    }})
}

async fn asking(dir: &Path, enabled: bool, lines: &[Value]) -> (Arc<dyn AgentProcess>, mpsc::Receiver<AgentOutput>) {
    let asks = lines.iter().map(|line| format!("echo '{line}'")).collect::<Vec<_>>().join("\n");
    let bin = script(
        dir,
        &format!(
            r#"
echo '{{"type":"system","subtype":"init","session_id":"s"}}'
{asks}
while IFS= read -r line; do
    case "$line" in
        *'"type":"control_response"'*) printf '%s\n' "$line" > reply; break ;;
    esac
done
"#
        ),
    );
    let mut spec = spec(dir);
    spec.server_forms = enabled;
    let (tx, rx) = mpsc::channel(32);
    let agent = agents::claude::spawn_at(bin, spec, tx, AgentOptions::default()).await.unwrap();
    assert_eq!(agent.capabilities().asking.server_requests.is_some(), enabled);
    (agent, rx)
}

fn reply(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("reply")).unwrap()).unwrap()
}

#[tokio::test]
async fn claude_takes_only_a_valid_response_to_a_pending_server_request() {
    let room = tempfile::tempdir().unwrap();
    let cancel = json!({"type":"control_cancel_request","request_id":"first"});
    let (agent, mut rx) = asking(room.path(), true, &[form("first"), form("second"), cancel]).await;
    let mut ids = Vec::new();
    loop {
        let item = waiting::task::for_signal("the forms and withdrawal", rx.recv()).await.unwrap();
        let AgentOutput::Event { body, .. } = item else { continue };
        if let EventBody::ApprovalResolved { approval_id, decision: None, .. } = &body {
            assert_eq!(approval_id.as_str(), "first");
            break;
        }
        if let EventBody::ApprovalRequested { approval_id, request, about, .. } = body {
            assert_eq!(about, About::Itself);
            let Asks::Server(form) = request.asks else { panic!("expected a form") };
            assert_eq!(form.server.as_str(), "reports");
            assert_eq!(form.message, "Export?");
            let ServerWants::Form { fields } = form.wants else { panic!() };
            assert_eq!(fields.iter().map(|field| field.key.as_str()).collect::<Vec<_>>(), ["format", "copy"]);
            ids.push(approval_id);
        }
    }
    let [first, second] = ids.as_slice() else { panic!("expected two requests") };
    let respond = |id: &protocol::model::ApprovalId, format: &str| Control::Decide {
        approval: id.clone(),
        decision: Decision::Respond(ServerAnswer::Accept { values: [("format".into(), json!(format))].into() }),
    };
    assert!(agent.control(&respond(first, "csv")).await.is_err());
    assert!(agent.control(&respond(second, "other")).await.is_err());
    agent.control(&respond(second, "csv")).await.unwrap();
    until_exit(&mut rx).await;
    assert_eq!(
        reply(room.path()),
        json!({"type":"control_response","response":{"subtype":"success","request_id":"second",
        "response":{"action":"accept","content":{"format":"csv"}}}})
    );
}

#[tokio::test]
async fn unsupported_requests_get_an_error_without_opening_a_card() {
    let mut url = form("form");
    url["request"] =
        json!({"subtype":"elicitation","mode":"url","mcp_server_name":"reports","url":"https://example.org"});
    let mut oversized = form("form");
    oversized["request"]["padding"] = Value::String("x".repeat(MAX_FORM_BYTES));
    for (enabled, request) in [(false, form("form")), (true, url), (true, oversized)] {
        let room = tempfile::tempdir().unwrap();
        let (_agent, mut rx) = asking(room.path(), enabled, &[request]).await;
        let output = until_exit(&mut rx).await;
        assert!(
            !output
                .iter()
                .any(|item| matches!(item, AgentOutput::Event { body: EventBody::ApprovalRequested { .. }, .. }))
        );
        if enabled {
            assert!(
                output
                    .iter()
                    .any(|item| matches!(item, AgentOutput::Event { body: EventBody::Notice { .. }, raw: None, .. }))
            );
        }
        let reply = reply(room.path());
        assert_eq!(reply["response"]["request_id"], "form");
        assert_eq!(reply["response"]["subtype"], "error");
    }
}
