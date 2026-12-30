use protocol::event::ChatEvent;
use protocol::model::InteractionMode;

#[test]
fn an_events_mode_keeps_its_form_and_typing_is_left_out() {
    let event = |more: &str| {
        format!(
            r#"{{"session_id":"s","seq":4,"ts_ms":1,"place":3{more},"body":{{"type":"tool_call_dropped","tool_use_id":"toolu_1"}}}}"#
        )
    };
    let said = event(r#","interaction":"conversation""#);
    let spoken: ChatEvent = serde_json::from_str(&said).unwrap();
    assert_eq!(spoken.interaction, InteractionMode::Conversation);
    assert_eq!(serde_json::to_string(&spoken).unwrap(), said);

    let typed = event("");
    let before: ChatEvent = serde_json::from_str(&typed).unwrap();
    assert_eq!(before.interaction, InteractionMode::Typing);
    assert_eq!(serde_json::to_string(&before).unwrap(), typed);

    let newer: ChatEvent = serde_json::from_str(&event(r#","interaction":"meeting""#)).unwrap();
    assert_eq!(newer.interaction, InteractionMode::Unknown);
}
