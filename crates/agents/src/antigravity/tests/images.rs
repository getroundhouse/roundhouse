#![cfg(test)]
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::McpContent;
use protocol::capability::conversation::Start;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::json;

use super::harness::{Harness, update};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// As `agy` 1.6.1 sent the result of the hub's browser taking a screenshot, with the picture saved to a file.
#[tokio::test]
async fn a_screenshot_agy_saved_to_a_file_comes_with_its_calls_result() {
    let said = "Took a screenshot of example.com\nThe chat's tab as it shows now: \"Example Domain\".";
    let saved = "[Resource offloaded to file:///home/.gemini/antigravity-cli/brain/session-1/.system_generated/steps/7/media_0.png]";
    let text = format!("{said}\n{saved}");
    let args = json!({ "ServerName": "browser", "ToolName": "take_screenshot", "Arguments": {} });
    let call = json!({ "toolCallId": "shot", "name": "call_mcp_tool", "args": args });
    let mut started = call.clone();
    started["sessionUpdate"] = "tool_call".into();
    started["status"] = "in_progress".into();
    let mut finished = call;
    finished["sessionUpdate"] = "tool_call_update".into();
    finished["status"] = "completed".into();
    finished["rawOutput"] = text.clone().into();
    finished["content"] = json!([{ "type": "content", "content": { "type": "text", "text": text } }]);
    let script = json!([{
        "on": "session/prompt",
        "actions": [update(&started), update(&finished), { "result": { "stopReason": "end_turn" } }]
    }]);
    let mode = super::super::claims::full_access();
    let mut h = Harness::seeded(&script, mode, Start::New { conversation: None }, |home| {
        let brain = home.join(".gemini").join("antigravity-cli").join("brain").join("session-1");
        let step = brain.join(".system_generated").join("steps").join("7");
        std::fs::create_dir_all(&step).unwrap();
        std::fs::write(step.join("media_0.png"), PNG).unwrap();
    });
    let agent = h.started().await;

    agent.prompt(Seq::FIRST, &Prompt::new("look at the page")).await.unwrap();
    let (content, attachments) = loop {
        if let AgentOutput::Event { body: EventBody::AgentUser { blocks, .. }, attachments, .. } = h.next().await
            && let [ContentBlock::CallResult { output: CallOutput::Mcp { content, .. }, .. }] = blocks.as_slice()
        {
            break (content.clone(), attachments);
        }
    };

    let [kept] = attachments.as_slice() else { panic!("{attachments:?}") };
    assert_eq!(kept.data.as_slice(), PNG);
    let image = McpContent::Image { image: kept.attachment.clone() };
    assert_eq!(content, [McpContent::Text { text: said.into() }, image]);
    agent.stop().await;
}
