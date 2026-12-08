use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::McpContent;
use serde_json::json;

use super::translate::mcp_result;

#[test]
fn a_null_structured_result_is_none() {
    let (sent, _) = mcp_result(&json!({"content": [{"type": "text", "text": "ok"}], "structuredContent": null}));
    let (given, _) = mcp_result(&json!({"content": [], "structuredContent": {"rows": 2}}));

    let ok = vec![McpContent::Text { text: "ok".into() }];
    assert_eq!(sent, CallOutput::Mcp { content: ok, summary: None, structured: None });
    assert_eq!(given, CallOutput::Mcp { content: Vec::new(), summary: None, structured: Some(json!({"rows": 2})) });
}
