use protocol::capability::Control;
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::ServerAnswer;
use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::harness::Harness;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn form() -> Value {
    json!({"serverName":"reports","mode":"form","message":"Export?","requestedSchema":{
        "type":"object","required":["format"],"properties":{"format":{"type":"string",
            "enum":["pdf","csv"],"enumNames":["Print","Spreadsheet"]}}
    }})
}

fn asking(params: &Value) -> Value {
    json!([{"on":"turn/start","actions":[
        {"result":{"turn":{"id":"asking"}}},
        {"method":"turn/started","params":{"turn":{"id":"asking"}}},
        {"method":"item/completed","params":{"item":{"type":"userMessage"}}},
        {"id":0,"method":"mcpServer/elicitation/request","params":params}
    ]}])
}

async fn reply(h: &mut Harness) -> Value {
    loop {
        if let AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, raw: Some(raw), .. } = h.next().await
            && kind == "test/request"
        {
            let value: Value = serde_json::from_str(&raw).unwrap();
            if value["params"]["id"] == 0 && value["params"].get("method").is_none() {
                return value["params"].clone();
            }
        }
    }
}

#[tokio::test]
async fn codex_gets_the_servers_choice_value_or_a_decision_without_fields() {
    let accept = |format: &str| ServerAnswer::Accept { values: [("format".to_string(), json!(format))].into() };
    for (answer, result) in [
        (accept("csv"), json!({"action":"accept","content":{"format":"csv"}})),
        (ServerAnswer::Decline, json!({"action":"decline"})),
        (ServerAnswer::Cancel, json!({"action":"cancel"})),
    ] {
        let mut h = Harness::new(&asking(&form()));
        let agent = h.started().await;
        let init = h.request("initialize").await;
        assert_eq!(init["params"]["capabilities"]["extensions"]["openai/standard-form-input"], json!({}));
        let start = h.request("thread/start").await;
        assert_eq!(start["params"]["threadSource"], "user");
        assert_eq!(start["params"]["config"]["features.mcp_2026_07_28"], true);
        agent.prompt(Seq::FIRST, &Prompt::new("Export")).await.unwrap();
        let id = loop {
            if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, request, .. }, .. } =
                h.next().await
            {
                let Asks::Server(server) = request.asks else { panic!("expected a server form") };
                assert_eq!(server.server.as_str(), "reports");
                break approval_id;
            }
        };
        let respond = |answer| Control::Decide { approval: id.clone(), decision: Decision::Respond(answer) };
        assert!(agent.control(&respond(accept("Spreadsheet"))).await.is_err());
        agent.control(&respond(answer)).await.unwrap();
        assert_eq!(reply(&mut h).await["result"], result);
        assert!(agent.control(&respond(ServerAnswer::Decline)).await.is_err());
        agent.stop().await;
    }
}

#[tokio::test]
async fn an_oversized_request_explains_the_refusal_without_opening_an_approval() {
    let mut params = form();
    params["reason"] = json!("a".repeat(512 * 1024));
    let mut h = Harness::new(&asking(&params));
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("Export")).await.unwrap();
    let warning = loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            assert!(!matches!(body, EventBody::ApprovalRequested { .. }));
            if let EventBody::Notice { message, .. } = body {
                break message;
            }
        }
    };
    assert_eq!(warning, "This form is too large for Roundhouse to show.");
    assert_eq!(reply(&mut h).await["error"]["message"], warning);
    agent.stop().await;
}

#[tokio::test]
async fn tool_permissions_and_url_requests_are_never_presented_as_server_forms() {
    let mut permission = form();
    permission["_meta"] = json!({"codex_approval_kind":"mcp_tool_call"});
    for params in [permission, json!({"mode":"url","serverName":"reports","url":"https://example.com"})] {
        let mut h = Harness::new(&asking(&params));
        let agent = h.started().await;
        agent.prompt(Seq::FIRST, &Prompt::new("Export")).await.unwrap();
        assert!(reply(&mut h).await.get("error").is_some());
        agent.stop().await;
    }
}

#[tokio::test]
async fn a_hub_that_cannot_relay_fields_never_gets_a_form() {
    let mut h = Harness::with_spec(&asking(&form()), crate::AgentOptions::default(), |spec| spec.server_forms = false);
    let agent = h.started().await;
    let init = h.request("initialize").await;
    assert!(init["params"]["capabilities"].get("extensions").is_none());
    let start = h.request("thread/start").await;
    assert!(start["params"].get("threadSource").is_none());
    assert_eq!(start["params"]["config"]["features.mcp_2026_07_28"], false);
    assert!(agent.capabilities().asking.server_requests.is_none());
    agent.prompt(Seq::FIRST, &Prompt::new("Export")).await.unwrap();
    assert!(reply(&mut h).await.get("error").is_some());
    agent.stop().await;
}
