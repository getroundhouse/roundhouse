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

#[tokio::test]
async fn codex_gets_short_files_with_the_prompt_and_a_steer_but_the_log_keeps_no_copy_of_their_text() {
    use protocol::attachment::MediaType;
    use protocol::event::EventBody;

    use crate::AgentOutput;
    use crate::testing::{Asking, attachment_file};

    let taken = json!({"method":"item/completed","params":{"item":{"type":"userMessage",
        "content":[{"type":"text","text":"error at line 42"}]}}});
    let mut h = Harness::new(&json!([
        {"on":"turn/start","actions":[{"result":{"turn":{"id":"turn"}}},taken]},
        {"on":"turn/steer","actions":[{"result":{"turnId":"turn"}},taken]}
    ]));
    let agent = h.started().await;
    let note = attachment_file(&h.room, "build.log", MediaType::Text, b"error at line 42");
    let image = attachment_file(&h.room, "shot.png", MediaType::Png, b"\x89PNG");
    let long = attachment_file(&h.room, "long.log", MediaType::Text, &vec![b'x'; 32 * 1024 + 1]);
    let tag = format!("<attachment name=\"build.log\" path=\"{}\">\nerror at line 42\n</attachment>", note.path);

    for (seq, method, words) in [(Seq::FIRST, "turn/start", "Why?"), (Seq::new(2), "turn/steer", "")] {
        let prompt = Prompt::carrying(words, vec![note.clone(), image.clone(), long.clone()]);
        agent.prompt(seq, &prompt).await.unwrap();

        let request = h.request(method).await;
        let mut expected = vec![
            json!({"type":"text","text":tag,"text_elements":[]}),
            json!({"type":"localImage","path":image.path}),
            json!({"type":"text","text":format!("<attachment name=\"long.log\" path=\"{}\" />", long.path),"text_elements":[]}),
        ];
        if !words.is_empty() {
            expected.push(json!({"type":"text","text":words,"text_elements":[]}));
        }
        assert_eq!(request["params"]["input"], json!(expected), "{method}");
        loop {
            if let AgentOutput::Event { body: EventBody::PromptTaken { prompt }, raw, .. } = h.next().await {
                assert_eq!(prompt, seq);
                assert!(!raw.as_deref().is_some_and(|line| line.contains("error at line 42")));
                break;
            }
        }
    }
    agent.stop().await;
}
