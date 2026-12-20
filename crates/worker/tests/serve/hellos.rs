use protocol::client::ErrorCode;
use protocol::worker::{
    Hello, HelloReply, WORKER_PROTOCOL_VERSION, WorkerCall, WorkerOutcome, WorkerRequest, WorkerResponse,
};
use protocol::{StampedBuild, frame};
use worker::Config;

use super::{config, replies_to};

pub(super) fn hello() -> WorkerRequest {
    WorkerRequest::Hello(Hello {
        durable_retries_v1: false,
        streams: false,
        protocol_version: WORKER_PROTOCOL_VERSION,
        oldest_protocol_version: Some(WORKER_PROTOCOL_VERSION),
        metrics_v1: false,
        keep_running_without_hub: false,
    })
}

/// One it doesn't know, and a known one with a value it can't read. Each is refused rather than left for the hub's call
/// to wait on until the connection closes.
#[tokio::test]
async fn a_request_from_a_newer_hub_is_refused_and_the_worker_carries_on() {
    let dir = tempfile::tempdir().unwrap();
    let calls = [
        frame::encode(&WorkerCall { id: 0, request: hello() }).unwrap(),
        b"{\"id\":1,\"request\":{\"method\":\"from_a_newer_hub\",\"path\":\"a\"}}\n".to_vec(),
        b"{\"id\":2,\"request\":{\"method\":\"account_for\",\"agent\":{\"newer\":true}}}\n".to_vec(),
        frame::encode(&WorkerCall { id: 3, request: hello() }).unwrap(),
    ];

    let answered = replies_to(config(dir.path(), None), &calls).await;

    for id in [1, 2] {
        assert!(matches!(&answered[&id], WorkerOutcome::Error(e) if e.code == ErrorCode::Unsupported), "{answered:?}");
    }
    assert!(matches!(answered[&3], WorkerOutcome::Response(WorkerResponse::Hello(_))), "it carried on");
}

#[tokio::test]
async fn a_refused_worker_says_so_even_to_a_request_it_cant_read() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config { refused: Some("another worker is serving it".into()), ..config(dir.path(), None) };
    let calls = [b"{\"id\":1,\"request\":{\"method\":\"account_for\",\"agent\":{\"newer\":true}}}\n".to_vec()];

    let answered = replies_to(config, &calls).await;

    assert!(matches!(&answered[&1], WorkerOutcome::Error(e) if e.code == ErrorCode::Conflict), "{answered:?}");
}

/// A hub also speaks the version before its current one, until the next break. The worker says which build it was
/// given.
#[tokio::test]
async fn a_worker_takes_a_hub_whose_hello_names_its_version_in_a_range() {
    let dir = tempfile::tempdir().unwrap();
    let ours = WORKER_PROTOCOL_VERSION;
    let hello = |protocol_version, oldest_protocol_version| {
        WorkerRequest::Hello(Hello {
            durable_retries_v1: false,
            streams: false,
            protocol_version,
            oldest_protocol_version,
            metrics_v1: false,
            keep_running_without_hub: false,
        })
    };
    let hellos = [hello(ours + 1, Some(ours)), hello(ours + 2, Some(ours + 1)), hello(ours, None)];
    let calls: Vec<_> = hellos
        .into_iter()
        .enumerate()
        .map(|(id, request)| frame::encode(&WorkerCall { id: id as u64, request }).unwrap())
        .collect();
    let config = Config { build: StampedBuild::new("given", 1).unwrap().into(), ..config(dir.path(), None) };

    let answered = replies_to(config, &calls).await;

    let build = Some("given".to_string());
    let chosen = WorkerOutcome::Response(WorkerResponse::Hello(HelloReply {
        durable_retries_v1: false,
        streams: false,
        protocol_version: ours,
        build,
        reports_what_it_holds: true,
        takes_history: protocol::model::AgentKind::ALL.to_vec(),
    }));
    assert_eq!(answered[&0], chosen, "a newer hub that still speaks this worker's version");
    assert!(matches!(&answered[&1], WorkerOutcome::Error(e) if e.code == ErrorCode::VersionMismatch), "{answered:?}");
    assert_eq!(answered[&2], chosen, "a hub from before ranges");
}
