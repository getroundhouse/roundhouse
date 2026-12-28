use protocol::client::{ApiError, ClientRequest, ErrorCode, HubFrame, ReplyOutcome};
use protocol::frame;

#[test]
fn a_refusal_keeps_its_form() {
    let unsupported = ApiError::new(ErrorCode::Unsupported, "no");
    let from_a_hub: HubFrame =
        frame::decode(br#"{"frame":"reply","id":4,"error":{"code":"unsupported","message":"no"}}"#).unwrap();
    assert_eq!(from_a_hub, HubFrame::Reply { id: 4, outcome: ReplyOutcome::Error(unsupported) });
}

#[test]
fn a_request_that_doesnt_decode_still_names_its_call() {
    let line = br#"{"id":7,"request":{"method":"session_decide","id":"s","approval_id":"a","decision":{"decision":"allow","remember":"for_the_project"}}}"#;

    let call = frame::read_call::<ClientRequest>(line).unwrap();

    assert_eq!(call.id, 7);
    assert!(call.request.is_err(), "it reads as a whole now");
    let known = frame::read_call::<ClientRequest>(br#"{"id":8,"request":{"method":"hub_status"}}"#).unwrap();
    assert_eq!((known.id, known.request.unwrap()), (8, ClientRequest::HubStatus));
    assert!(frame::read_call::<ClientRequest>(br#"{"request":{"method":"hub_status"}}"#).is_err(), "it names no call");
}

/// Only a reply's `id` counts, since other frames may carry an `id` too.
#[test]
fn the_call_a_reply_that_doesnt_decode_was_for_can_still_be_read() {
    let reply = br#"{"frame":"reply","id":3,"response":{"result":"from_a_newer_hub"}}"#;
    let event = br#"{"frame":"from_a_newer_hub","id":3}"#;

    assert!(frame::decode::<HubFrame>(reply).is_err(), "it reads as a whole now");
    assert_eq!(frame::reply_id(reply), Some(3));
    assert_eq!(frame::reply_id(event), None);
}
