#![cfg(test)]
use std::sync::Arc;

use serde_json::{Value, json};
use test_worker::ExecutionsLink;

use super::harness::{accepted, item, started};
use super::serving::Hub;
use super::shared_connection::Chat;

#[tokio::test]
async fn what_the_agent_is_writing_can_be_read_until_the_stream_has_it() {
    let writes = |message: &str| {
        json!({"method":"item/agentMessage/delta",
        "params":{"threadId":"thread","turnId":"one","itemId":message,"delta":"Found"}})
    };
    let done = |message: &str| item("one", &json!({"type":"agentMessage","id":message,"text":"Found it"}), true);
    let rules: Value = json!([{"on":"turn/start","actions":[
        accepted("one"), started("one"), writes("first"), "hold-while writing", done("first"), writes("second")
    ]}]);
    let chat = Chat::new("s", &rules);
    let hold = chat.room.path().join("writing");
    std::fs::write(&hold, "").unwrap();
    let link = Arc::new(ExecutionsLink::to(chat.connect().1));
    // The stream moves on only as far as this reads, and what's written doesn't wait for it.
    let hub = Hub::open(&link, &chat.id, None).await;
    let client = link.client();
    chat.deliver(&client, "a", 1).await;

    let writing = |expected: &'static str| {
        let (client, id) = (client.clone(), chat.id.clone());
        async move {
            waiting::task::wait_ok_async(|| async {
                let output = client.output(id.clone()).snapshot().await.unwrap();
                let messages: Vec<_> = output.messages.iter().map(|message| message.message_id.as_str()).collect();
                if messages == [expected] { Ok(()) } else { Err(format!("{messages:?}")) }
            })
            .await;
        }
    };
    writing("first").await;
    std::fs::remove_file(&hold).unwrap();
    writing("second").await;
    drop(hub);
}
