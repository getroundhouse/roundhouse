use client_core::{Hub, Introduction, View};
use protocol::client::voice::VoiceClient;
use protocol::model::Ending;
use test_hub::{TestHub, Turn};

#[test]
fn a_chat_shown_elsewhere_hears_how_a_reply_went_on_the_device_with_the_conversation() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let chat = test_hub.chat(&workspace, Turn::Idle, Vec::new());
    let speaking = test_hub.connector_with_seven()(&Introduction::on("test", "Studio")).unwrap();
    let showing = test_hub.connector_with_seven()(&"test".into()).unwrap();
    let hub = Hub::caught_up_on(&showing);
    let feed = hub.records().unwrap();
    waiting::thread::wait("the records", || feed.connected());
    let _open = hub.open_transcript(&chat, View::Own);

    speaking.send(|api: VoiceClient| api.start(chat.clone())).wait().unwrap().unwrap();
    speaking.send(|api: VoiceClient| api.heard(chat.clone(), "m1".into(), Ending::ToTheEnd)).wait().unwrap().unwrap();

    waiting::thread::wait("how the reply went", || {
        feed.snapshot().replies_heard(&chat).iter().map(|heard| heard.ending).eq([Ending::ToTheEnd])
    });
}
