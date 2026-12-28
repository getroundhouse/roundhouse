use client_core::{Hub, Introduction, View};
use protocol::model::{Ending, SessionStatus};
use test_hub::TestHub;

#[test]
fn a_chat_shown_elsewhere_hears_how_a_reply_went_on_the_device_with_the_conversation() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let chat = test_hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let speaking = test_hub.connector_with_seven()(&Introduction::on("test", "Studio")).unwrap();
    let showing = test_hub.connector_with_seven()(&"test".into()).unwrap();
    let hub = Hub::caught_up_on(&showing);
    let feed = hub.records().unwrap();
    waiting::thread::wait("the records", || feed.connected());
    let session = feed.snapshot().session(&chat).unwrap().clone();
    let _open = hub.open_transcript(&session, View::Own);

    speaking.session_conversation_start(&chat).unwrap();
    speaking.session_reply_heard(&chat, "m1".into(), Ending::ToTheEnd).unwrap();

    waiting::thread::wait("how the reply went", || {
        feed.snapshot().replies_heard(&chat).iter().map(|heard| heard.ending).eq([Ending::ToTheEnd])
    });
}
