#![cfg(test)]
//! A scripted Codex with a pipe that blocks mid-write. The adapter tests the reply deadline and late answers.

use agents::REPLY_WAIT;
use protocol::capability::Control;
use protocol::capability::settings::{Effort, Settings};
use protocol::model::RunId;
use serde_json::json;

use super::harness::{Chat, accepted, advance, started};
use crate::session::commands::STOP_WAIT;
use crate::session::lane::{Asked, Question};

#[tokio::test]
async fn a_stop_during_a_partial_steer_ends_the_process_and_settles_the_prompt_after_exit() {
    let mut chat = Chat::new(&json!([{
        "on":"turn/start","actions":[accepted("one"), started("one"), "begin-next", "hold-while reading"]
    }]))
    .await;
    chat.hold("reading");
    chat.deliver("a", 1);
    chat.until("a accepted in one").await;
    let mut steer = chat.delivery("b", 2);
    steer.handoff.prompt.text = "x".repeat(4 << 20);
    chat.hub.deliver(steer).unwrap();
    waiting::task::wait("part of the steer to be taken", || chat.room.path().join("next-begun").exists()).await;

    chat.hub.stop().unwrap();
    assert!(chat.session.lane().ending(None));
    assert!(chat.room.path().join("pid").exists());
    advance(STOP_WAIT).await;

    assert_eq!(
        chat.until("stopped").await,
        [
            "b unsettled",
            "terminating, run 1",
            "run 1 exited as asked mid-turn",
            "b unconfirmed",
            "idle, ready",
            "stopped"
        ]
    );
    assert!(!chat.room.path().join("pid").exists());
    assert_eq!(chat.asked(), ["thread/start", "turn/start"]);
}

#[tokio::test]
async fn a_stop_ends_an_agent_that_a_change_of_settings_is_still_being_written_to() {
    let mut chat = Chat::new(&json!([{
        "on":"turn/start","actions":[accepted("one"), started("one"), "begin-next", "hold-while reading"]
    }]))
    .await;
    chat.hold("reading");
    chat.deliver("a", 1);
    chat.until("a accepted in one").await;
    let mut steer = chat.delivery("b", 2);
    steer.handoff.prompt.text = "x".repeat(4 << 20);
    chat.hub.deliver(steer).unwrap();
    waiting::task::wait("part of the steer to be taken", || chat.room.path().join("next-begun").exists()).await;
    advance(REPLY_WAIT).await;
    chat.until("b unsettled").await;

    let settings = Settings { effort: Some(Effort::Low), ..Settings::default() };
    let control = Box::new(Control::Change(settings));
    let question = Some(Question { control: control.clone(), tool_servers: None });
    let asked = Asked { id: "c".into(), run: RunId::new(1), launch: None, question, repeated: Some(control) };
    chat.hub.control(asked).unwrap();
    // The session begins the change, then hears of the Stop.
    tokio::task::yield_now().await;
    chat.hub.stop().unwrap();
    tokio::task::yield_now().await;
    advance(STOP_WAIT).await;

    let read = chat.until("stopped").await;
    assert_eq!(read[read.len() - 3..], ["b unconfirmed", "idle, ready", "stopped"], "{read:?}");
    assert!(!chat.room.path().join("pid").exists());
}
