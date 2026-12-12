#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::prompts::Extras;
use protocol::model::Seq;
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::json;

use super::harness::Harness;
use crate::AgentProcess;

#[tokio::test]
async fn a_prompts_hidden_context_starts_its_turn_before_how_to_talk() {
    let mut h = Harness::new(&json!([{"on":"turn/start","actions":[{"result":{"turn":{"id":"turn"}}}]}]));
    let agent = h.started().await;
    let sender = PromptFrom::Session { session: "s-split".into() }.hidden_context().unwrap();
    let (prompt, extras) =
        (Prompt::new("Move the JSON parser"), Extras { context: Some(sender.clone()), ..Extras::default() });

    agent.control(&Control::Prompt { seq: Seq::FIRST, prompt: prompt.said_out_loud(), extras }).await.unwrap();

    let start = h.request("turn/start").await;
    let told: Vec<&str> =
        start["params"]["input"].as_array().unwrap().iter().map(|block| block["text"].as_str().unwrap()).collect();
    assert_eq!(told[0], sender);
    assert!(told[1].starts_with("(Roundhouse: the person said this out loud"), "{told:?}");
    assert_eq!(told[2..], ["Move the JSON parser"]);
    agent.stop().await;
}
