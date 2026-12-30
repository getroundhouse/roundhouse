//! What the adapter sends the CLI before a prompt, each as a separate block.

use agents::claude::spawn_at;
use agents::{AgentOptions, Handoff};
use protocol::attachment::{Attachment, AttachmentFile, MediaType};
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::Value;
use tokio::sync::mpsc;

use super::process::{lines_read, script, spec};

const KEEPS_EACH_LINE: &str = r#"while read -r line; do
printf '%s\n' "$line" >> lines
uuid=$(printf '%s' "$line" | sed 's/.*"uuid":"\([^"]*\)".*/\1/')
printf '{"type":"command_lifecycle","command_uuid":"%s","state":"started"}\n' "$uuid"
done"#;

fn told(line: &Value) -> Vec<&str> {
    line["message"]["content"].as_array().unwrap().iter().map(|block| block["text"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a_prompts_hidden_context_is_its_first_block_before_how_to_talk_and_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel(16);
    let agent =
        spawn_at(script(dir.path(), KEEPS_EACH_LINE), spec(dir.path()), tx, AgentOptions::default()).await.unwrap();
    let sender = PromptFrom::Chat { chat: "s-split".into() }.agent_context(protocol::model::Seq::new(417));
    let path = dir.path().join("build.log");
    std::fs::write(&path, "error at line 42").unwrap();
    let attachment =
        Attachment { id: "a".into(), name: "build.log".into(), media_type: MediaType::Text, size_bytes: 16 };
    let log = AttachmentFile { attachment, path: path.to_string_lossy().into_owned() };
    let prompts = [Prompt::new("Move the JSON parser").said_out_loud(), Prompt::carrying("Why?", vec![log])];

    for (id, prompt) in ["said", "carrying"].into_iter().zip(prompts) {
        let handoff = Handoff { context: Some(sender.clone()), ..agents::testing::handoff(id, prompt) };
        agent.hand_off(&handoff).await.unwrap();
    }

    let lines = lines_read(dir.path()).await;
    let (said, carrying) = (told(&lines[0]), told(&lines[1]));
    assert_eq!(said[0], sender);
    assert!(said[1].starts_with("(Roundhouse: the person said this out loud"), "{said:?}");
    assert_eq!(said[2..], ["Move the JSON parser"]);
    assert_eq!(carrying[0], sender);
    assert!(carrying[1].starts_with("<attachment name=\"build.log\""), "{carrying:?}");
    assert_eq!(carrying[2..], ["Why?"]);
    agent.stop().await;
}
