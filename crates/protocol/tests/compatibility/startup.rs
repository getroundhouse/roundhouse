use protocol::client::startup::{Startup, StartupFailure};

#[rrpc::message]
enum Newer {
    #[n(2)]
    UpdatingDatabase {
        #[n(1)]
        percent: u8,
        #[n(2)]
        left_s: u32,
    },
    #[n(4)]
    Failed(#[n(1)] NewerFailure),
    #[n(9)]
    MovingAttachments(#[n(1)] String),
}

#[rrpc::message]
enum NewerFailure {
    #[n(9)]
    NoMemory,
}

#[test]
fn a_client_keeps_waiting_through_a_newer_hubs_steps_and_still_hears_it_fail() {
    let read = |newer: Newer| rrpc::decode::<Startup>(&rrpc::encode(newer).unwrap());

    assert_eq!(read(Newer::MovingAttachments("two".into())), Ok(Startup::Unknown));
    assert_eq!(read(Newer::UpdatingDatabase { percent: 43, left_s: 9 }), Ok(Startup::UpdatingDatabase { percent: 43 }));
    assert_eq!(read(Newer::Failed(NewerFailure::NoMemory)), Ok(Startup::Failed(StartupFailure::Unknown)));
}
