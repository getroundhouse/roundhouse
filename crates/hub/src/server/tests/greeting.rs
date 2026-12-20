use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientResponse, ErrorCode, HUB_SPEAKS, HelloReply, HubFrame, ReplyOutcome,
};
use protocol::versions::Versions;

use super::connection::{Connection, call};
use crate::hub::tests::hub_in;

fn hello(newest: impl std::fmt::Display, oldest: Option<u32>) -> String {
    let oldest = oldest.map_or_default(|oldest| format!(r#","oldest_protocol_version":{oldest}"#));
    format!(r#"{{"method":"hello","client":"test","protocol_version":{newest}{oldest}}}"#)
}

const STATUS: &str = r#"{"method":"hub_status"}"#;

#[derive(Clone)]
enum Then {
    Greets(u32),
    ShowsStatus,
    Refuses(ErrorCode, String),
    /// Refuses a hello that names no version it speaks, saying which it does.
    RefusesVersions,
    /// Closes the connection without a reply.
    Closes,
}

impl Then {
    fn holds(&self, reply: Option<&HubFrame>, id: u64) -> bool {
        let Some(HubFrame::Reply { id: answered, outcome }) = reply else {
            return matches!((self, reply), (Then::Closes, None));
        };
        *answered == id
            && match (self, outcome) {
                (
                    Then::Greets(version),
                    ReplyOutcome::Response(ClientResponse::Hello(HelloReply { protocol_version, .. })),
                ) => protocol_version == version,
                (Then::ShowsStatus, ReplyOutcome::Response(ClientResponse::HubStatus(status))) => {
                    let speaks = Versions::from_hello(status.protocol_version, status.oldest_protocol_version);
                    status.pid == std::process::id() && speaks == HUB_SPEAKS
                }
                (Then::Refuses(code, says), ReplyOutcome::Error(error)) => {
                    error.code == *code && error.message.contains(says.as_str())
                }
                (Then::RefusesVersions, ReplyOutcome::Error(error)) => {
                    error.code == ErrorCode::VersionMismatch
                        && error.hub.as_ref().is_some_and(|hub| !hub.version.is_empty() && hub.speaks == HUB_SPEAKS)
                }
                _ => false,
            }
    }
}

type Step = (String, u64, Then);

fn calls(requests: Vec<(&str, Then)>) -> Vec<Step> {
    (1..).zip(requests).map(|(id, (request, then))| (call(id, request), id, then)).collect()
}

/// Each from a client that says only its own version: 3 and 4, which it stopped speaking, 6, which its clients speak,
/// and 7, which it doesn't.
fn spelled_out() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        ("a hello at version 3", calls(vec![(&hello(3, None), Then::RefusesVersions), (STATUS, Then::Closes)])),
        ("a hello at version 4", calls(vec![(&hello(4, None), Then::RefusesVersions), (STATUS, Then::Closes)])),
        ("a hello at version 6", calls(vec![(&hello(6, None), Then::Greets(6)), (STATUS, Then::ShowsStatus)])),
        ("a hello at version 7", calls(vec![(&hello(7, None), Then::RefusesVersions), (STATUS, Then::Closes)])),
    ]
}

/// A refusal that closes the connection is followed by a request for the hub's status, which goes unanswered.
fn cases() -> Vec<(&'static str, Vec<Step>)> {
    let (ours, newest) = (CLIENT_PROTOCOL_VERSION, HUB_SPEAKS.newest);
    let (hello_ours, hello_oldest, newer_range) =
        (hello(ours, None), hello(HUB_SPEAKS.oldest, None), hello(newest + 1, Some(ours)));
    let (past_range, unspoken, unreadable) =
        (hello(newest + 2, Some(newest + 1)), hello(9999, None), hello(r#""3""#, None));
    let mismatch = |says: &str| Then::Refuses(ErrorCode::VersionMismatch, says.to_string());
    let past = mismatch(&format!("protocols {} to {}", newest + 1, newest + 2));
    let unsupported = || Then::Refuses(ErrorCode::Unsupported, String::new());
    let setup = r#"{"method":"workspace_setup_log","id":"w"}"#;
    // A request this hub knows, in a form it can't read: a decision with none.
    let undecided = r#"{"method":"session_decide","id":"s","approval_id":"a"}"#;
    let mut cases = spelled_out();
    cases.extend([
        ("a hello at this version", calls(vec![(&hello_ours, Then::Greets(ours)), (STATUS, Then::ShowsStatus)])),
        (
            "a hello at the oldest version this hub speaks",
            calls(vec![(&hello_oldest, Then::Greets(HUB_SPEAKS.oldest)), (STATUS, Then::ShowsStatus)]),
        ),
        (
            "a hello naming a range that reaches past the newest version this hub speaks",
            calls(vec![(&newer_range, Then::Greets(newest)), (STATUS, Then::ShowsStatus)]),
        ),
        (
            "a hello naming a range that starts past this version",
            calls(vec![(&past_range, past), (STATUS, Then::Closes)]),
        ),
        ("a hello at a version this hub doesn't speak", calls(vec![(&unspoken, mismatch("")), (STATUS, Then::Closes)])),
        // One it can't read can't be a hello it answers, so it's refused as any first request but a hello is.
        ("a hello this hub can't read", calls(vec![(&unreadable, mismatch("")), (STATUS, Then::Closes)])),
        ("a request before a hello", calls(vec![(setup, mismatch("")), (STATUS, Then::Closes)])),
        ("status before hello", calls(vec![(STATUS, mismatch(""))])),
        ("restart before hello", calls(vec![(r#"{"method":"hub_restart"}"#, mismatch(""))])),
        ("shutdown before hello", calls(vec![(r#"{"method":"hub_shutdown"}"#, mismatch(""))])),
        (
            "a request this hub doesn't know",
            calls(vec![
                (&hello_ours, Then::Greets(ours)),
                (r#"{"method":"from_a_newer_client","path":"a"}"#, unsupported()),
                (STATUS, Then::ShowsStatus),
            ]),
        ),
        (
            "a request this hub can't read",
            calls(vec![(&hello_ours, Then::Greets(ours)), (undecided, unsupported()), (STATUS, Then::ShowsStatus)]),
        ),
        ("a frame naming no call", vec![(r#"{"request":{"method":"hub_status"}}"#.to_string(), 1, Then::Closes)]),
    ]);
    cases
}

/// Each case opens a new connection, which leaves the hub as it found it, so every case shares one hub.
#[tokio::test]
async fn a_hub_greets_refuses_or_closes_a_connection_by_its_first_frames() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());

    for (case, steps) in cases() {
        let mut connection = Connection::open(&hub);
        for (line, id, then) in steps {
            let reply = connection.send(&line, case).await;

            assert!(then.holds(reply.as_ref(), id), "{case}, call {id}: {reply:?}");
        }
    }
}

/// A client is on the device its key names whatever its hello says, even nothing or something the hub can't show, so a
/// request that needs a device is never refused for want of one.
#[tokio::test]
async fn a_request_that_needs_a_device_takes_the_one_its_key_names() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let ours = CLIENT_PROTOCOL_VERSION;
    let on =
        |device: &str| format!(r#"{{"method":"hello","client":"test","protocol_version":{ours},"device":{device}}}"#);
    let start = r#"{"method":"session_conversation_start","id":"no-such-chat"}"#;
    let cases = [
        ("no device", hello(ours, None)),
        ("a device", on(r#"{"id":"d1","name":"Mac Studio"}"#)),
        ("a device whose name can't be shown", on(r#"{"id":"d1","name":"Mac\u0007Studio"}"#)),
        ("a device with no ID", on(r#"{"id":" ","name":"Mac Studio"}"#)),
    ];

    for (case, hello) in cases {
        let mut connection = Connection::open(&hub);
        // Past the device, to the chat, which isn't there.
        let then = Then::Refuses(ErrorCode::NotFound, String::new());
        for (line, id, then) in calls(vec![(&hello, Then::Greets(ours)), (start, then)]) {
            let reply = connection.send(&line, case).await;

            assert!(then.holds(reply.as_ref(), id), "{case}, call {id}: {reply:?}");
        }
    }
}

const RETIRED_WORKSPACE_CREATE: &str =
    r#"{"method":"workspace_create","repo_id":"p","name":null,"base_ref":null,"client_request_id":"q"}"#;

/// Spelled out, since the protocol no longer has them.
#[tokio::test]
async fn a_request_this_hub_no_longer_answers_is_refused_as_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let retired = [
        r#"{"method":"pairing_start"}"#,
        r#"{"method":"pairing_wait","code":"test"}"#,
        r#"{"method":"device_list"}"#,
        r#"{"method":"device_revoke","id":"a-test-key"}"#,
        r#"{"method":"hub_update_to","version":"0.1.9"}"#,
        r#"{"method":"feed_subscribe","subscription_id":2}"#,
        r#"{"method":"session_subscribe","id":"s","from_seq":5,"subscription_id":3}"#,
        r#"{"method":"session_subscribe_places","id":"s","subagent":null,"from_place":1,"subscription_id":4}"#,
        r#"{"method":"session_unsubscribe","subscription_id":3}"#,
        r#"{"method":"github_subscribe","subscription_id":3,"shown":{"workspaces":["w"],"references":[]}}"#,
        r#"{"method":"terminal_watch","id":"t","subscription_id":4}"#,
        r#"{"method":"records_list"}"#,
        r#"{"method":"session_subagents","id":"s"}"#,
        r#"{"method":"session_proposals","id":"s"}"#,
        r#"{"method":"session_replies_heard","id":"s"}"#,
        r#"{"method":"session_account","id":"s"}"#,
        r#"{"method":"workspace_changed_files","id":"w","after":{"untracked":true,"path":"a.js"}}"#,
        r#"{"method":"repo_add","path":"/r"}"#,
        r#"{"method":"repo_list"}"#,
        RETIRED_WORKSPACE_CREATE,
        r#"{"method":"workspace_list","include_archived":true}"#,
        r#"{"method":"workspace_status","id":"w"}"#,
        r#"{"method":"workspace_diff","id":"w"}"#,
        r#"{"method":"session_list","workspace_id":"w"}"#,
        r#"{"method":"session_get","id":"s"}"#,
        r#"{"method":"repo_add_linked","repository":{"by":"github","id":"R_example"}}"#,
        r#"{"method":"comment_list","workspace_id":"w"}"#,
        r#"{"method":"workspace_pull_request","id":"w"}"#,
    ];

    for version in [HUB_SPEAKS.oldest, HUB_SPEAKS.newest] {
        let mut connection = Connection::open(&hub);
        let unsupported = || Then::Refuses(ErrorCode::Unsupported, String::new());
        let mut steps = vec![(hello(version, None), Then::Greets(version))];
        steps.extend(retired.iter().map(|line| ((*line).to_string(), unsupported())));
        steps.push((STATUS.to_string(), Then::ShowsStatus));
        for (line, id, then) in calls(steps.iter().map(|(line, then)| (line.as_str(), then.clone())).collect()) {
            let reply = connection.send(&line, "a request no longer answered").await;

            assert!(then.holds(reply.as_ref(), id), "version {version}, {line}: {reply:?}");
        }
    }
}

#[tokio::test]
async fn a_retired_workspace_create_with_a_negotiated_operation_id_is_refused_without_disconnecting() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let version = CLIENT_PROTOCOL_VERSION;
    let hello =
        format!(r#"{{"method":"hello","client":"test","protocol_version":{version},"durable_retries_v1":true}}"#);
    let old_call = format!(r#"{{"id":2,"operation_id":"q","request":{RETIRED_WORKSPACE_CREATE}}}"#);
    let mut connection = Connection::open(&hub);
    let greeted = connection.send(&call(1, &hello), "negotiate durable retries").await;
    assert!(matches!(
        greeted,
        Some(HubFrame::Reply {
            outcome: ReplyOutcome::Response(ClientResponse::Hello(HelloReply { durable_retries_v1: true, .. })),
            ..
        })
    ));
    let reply = connection.send(&old_call, "retired workspace creation").await;
    assert!(
        Then::Refuses(ErrorCode::InvalidRequest, "cannot keep an operation ID".to_owned()).holds(reply.as_ref(), 2),
        "{reply:?}"
    );
    let status = connection.send(&call(3, STATUS), "status after the refusal").await;
    assert!(Then::ShowsStatus.holds(status.as_ref(), 3), "{status:?}");
}
