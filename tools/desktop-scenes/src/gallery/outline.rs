/// The row of the event that took it. It has more than a screen of chat above it, so the list, opening at the chat's
/// end, can bring it to the bottom.
pub(super) const FOURTEENTH_PROMPT: &str = "outline-prompt/53";

#[test]
fn the_fourteenth_prompt_is_in_the_row_named() {
    use client_core::transcript_log::TranscriptLog;
    use protocol::event::EventBody;
    use protocol::model::{Place, PromptLine, Seq};
    use spec_screens::long_chats::many_turns;
    use test_hub::{TestHub, Turn};

    let hub = TestHub::new();
    let repo = hub.project("r");
    let ws = hub.workspace(&repo, "w");
    let chat = hub.chat(&ws, Turn::Idle, many_turns());

    let events = hub.events_from(&chat, Seq::new(1));
    let mut prompts = events.iter().filter(|event| matches!(event.body, EventBody::UserPrompt { .. }));
    let fourteenth = PromptLine::of(prompts.nth(13).unwrap()).unwrap();
    let mut log = TranscriptLog::new(Place::default());
    for event in hub.placed_from(&chat, None, Place::new(1)) {
        log.apply_event(event);
    }

    // Taken straight after it's recorded, so in the row after the one its place gives.
    assert_eq!(FOURTEENTH_PROMPT, format!("outline-prompt/{}", log.prompt_row(&fourteenth)));
}
