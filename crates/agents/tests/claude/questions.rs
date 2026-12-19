use agents::{AgentOptions, ChatQuestions, ToolServers};
use protocol::fixtures::mcp::{headers, offering_tasks};
use protocol::worker::{ASK_PARENT, ASK_QUESTION, ToolsToken};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::process::{script, spec, until_exit};

#[tokio::test]
async fn chat_questions_install_one_hook_and_deny_a_child_before_any_permission_prompt() {
    let room = tempfile::tempdir().unwrap();
    let mut spec = spec(room.path());
    spec.chat_questions = true;
    spec.tools_token = Some(ToolsToken::new("local"));
    let questions = ChatQuestions::for_launch(&spec);
    let tools = ToolServers {
        token: spec.tools_token.take().unwrap(),
        config: room.path().join("servers.json"),
        tools_url: "http://127.0.0.1:12345/mcp".into(),
        browser_url: None,
        computer: None,
        hubs: Vec::new(),
    };
    let options = AgentOptions { questions: questions.clone(), tools: Some(tools), ..AgentOptions::default() };
    let bin = script(
        room.path(),
        r#"
printf '%s\n' "$@" > args
IFS= read -r initialize
printf '%s\n' "$initialize" > init
echo '{"type":"control_response","response":{"subtype":"success","request_id":"roundhouse-login-initialize","response":{}}}'
echo '{"type":"system","subtype":"init","session_id":"s"}'
echo '{"type":"control_request","request_id":"c","request":{"subtype":"hook_callback","callback_id":"roundhouse-question","tool_use_id":"child","input":{"tool_use_id":"child","hook_event_name":"PreToolUse","tool_name":"mcp__roundhouse__ask_question","agent_id":"other"}}}'
while IFS= read -r line; do
    case "$line" in
        *'"request_id":"c"'*) printf '%s\n' "$line" > denied; break ;;
    esac
done
echo '{"type":"control_request","request_id":"m","request":{"subtype":"hook_callback","callback_id":"roundhouse-question","tool_use_id":"toolu_1","input":{"tool_use_id":"toolu_1","hook_event_name":"PreToolUse","tool_name":"mcp__roundhouse__ask_question"}}}'
while IFS= read -r line; do
    case "$line" in
        *'"request_id":"m"'*) printf '%s\n' "$line" > allowed; break ;;
    esac
done
"#,
    );
    let (tx, mut rx) = mpsc::channel(32);
    let run = spec.run;
    let process = agents::claude::spawn_at(bin, spec, tx, options).await.unwrap();
    assert!(process.capabilities().asking.chat_questions.is_some());
    assert!(process.capabilities().asking.questions.is_some());
    until_exit(&mut rx).await;
    let read = |file| -> Value { serde_json::from_slice(&std::fs::read(room.path().join(file)).unwrap()).unwrap() };
    let args = std::fs::read_to_string(room.path().join("args")).unwrap();
    assert!(args.contains("--disallowedTools\nAskUserQuestion\n"));
    let hook = &read("init")["request"]["hooks"]["PreToolUse"][0];
    assert_eq!(hook["matcher"], "^mcp__roundhouse__(ask_question|withdraw_question)$");
    assert_eq!(hook["hookCallbackIds"], json!(["roundhouse-question"]));
    let denied = &read("denied")["response"]["response"]["hookSpecificOutput"];
    assert_eq!(denied["permissionDecision"], "deny");
    assert_eq!(denied["permissionDecisionReason"], ASK_PARENT);
    assert_eq!(read("allowed")["response"]["response"], json!({}), "{}", read("allowed"));
    let params = json!({"name":ASK_QUESTION, "arguments":{}});
    assert_eq!(
        questions.for_request(&headers("tools/call", Some(ASK_QUESTION)), &offering_tasks("tools/call", &params)),
        Some(run)
    );
}
