use protocol::capability::Report;
use protocol::client::HubStatus;
use protocol::fixtures::limits::models_week;
use protocol::frame;
use protocol::model::RunId;
use protocol::tail::Tail;
use protocol::worker::{
    Received, RunningAgent, RunningAgentsReply, WorkerCall, WorkerFrame, WorkerRequest, WorkerResponse,
};

#[test]
fn what_a_hub_asks_of_a_worker_it_reconnects_to_keeps_its_form() {
    let calls = [
        (WorkerRequest::Stop, &br#"{"id":1,"request":{"method":"stop"}}"#[..]),
        (WorkerRequest::RunningAgents, br#"{"id":1,"request":{"method":"running_agents"}}"#),
        (
            WorkerRequest::Received(Received { through: 12 }),
            br#"{"id":1,"request":{"method":"received","through":12}}"#,
        ),
    ];
    for (request, line) in calls {
        assert_eq!(frame::encode(&WorkerCall { id: 1, request }).unwrap(), [line, b"\n"].concat());
    }

    let reply: WorkerResponse =
        frame::decode(br#"{"result":"running_agents","agents":[{"session_id":"s","run":4,"capabilities":{}}]}"#)
            .unwrap();
    let running = RunningAgent {
        session_id: "s".into(),
        run: RunId::new(4),
        capabilities: Box::default(),
        unread: None,
        approvals: None,
    };
    assert_eq!(reply, WorkerResponse::RunningAgents(RunningAgentsReply { agents: vec![running] }));
}

/// A worker from before doesn't say, so it reads as none rather than as nothing held.
#[test]
fn what_a_worker_holds_of_its_agents_line_keeps_its_form_and_reads_as_unsaid_from_one_that_says_nothing() {
    let holding = RunningAgent {
        session_id: "s".into(),
        run: RunId::new(4),
        capabilities: Box::default(),
        unread: Some(vec![protocol::model::Seq::new(3), protocol::model::Seq::new(5)]),
        approvals: Some(vec!["a".into()]),
    };
    let nothing = RunningAgent { unread: Some(vec![]), approvals: Some(vec![]), ..holding.clone() };
    let said = |agent: &RunningAgent| String::from_utf8(frame::encode(agent).unwrap()).unwrap();
    assert!(said(&holding).contains(r#""unread":[3,5],"approvals":["a"]"#));
    assert!(said(&nothing).contains(r#""unread":[],"approvals":[]"#), "a worker holding nothing says so");
    let unsaid = RunningAgent { unread: None, approvals: None, ..holding.clone() };
    assert!(
        !said(&unsaid).contains("unread") && !said(&unsaid).contains(r#""approvals":["#),
        "one that says nothing leaves them out"
    );
    let line = br#"{"session_id":"s","run":4,"capabilities":{},"unread":[3,5],"approvals":["a"]}"#;

    let older: RunningAgent = frame::decode(br#"{"session_id":"s","run":4,"capabilities":{}}"#).unwrap();
    assert_eq!((older.unread, older.approvals), (None, None));
    let read: RunningAgent = frame::decode(line).unwrap();
    assert_eq!((read.unread, read.approvals), (holding.unread, holding.approvals));
}

/// Numbered for a hub that asked the worker to keep running without it, and not otherwise.
#[test]
fn what_a_worker_sends_keeps_its_form_numbered_and_not() {
    let report = Report::AccountLimits { limits: vec![], complete: false, gone: vec![] };
    let numbered =
        WorkerFrame::AgentReport { session_id: "s".into(), run: RunId::new(4), report, seq: Some(9), timing: None };
    let line = br#"{"frame":"agent_report","session_id":"s","run":4,"report":{"report":"account_limits","limits":[]},"seq":9}"#;
    assert_eq!(frame::encode(&numbered).unwrap(), [&line[..], b"\n"].concat());

    let unnumbered: WorkerFrame = frame::decode(
        br#"{"frame":"agent_report","session_id":"s","run":4,"report":{"report":"account_limits","limits":[]}}"#,
    )
    .unwrap();
    let WorkerFrame::AgentReport { seq, .. } = unnumbered else { panic!("{unnumbered:?}") };
    assert_eq!(seq, None);
}

#[test]
fn a_worker_that_says_every_limit_its_account_has_says_so_and_keeps_its_form() {
    let line = br#"{"frame":"agent_report","session_id":"s","run":4,"report":{"report":"account_limits","limits":[{"id":"seven_days/Fable","label":"Fable","group":"Weekly by model","amount":{"kind":"share","used_percent":88},"window_minutes":10080,"resets_at_ms":9,"covers":{"of":"other"},"at_zero":"stops","heard_at_ms":null,"standing":"other"}],"complete":true}}"#;
    let frame: WorkerFrame = frame::decode(line).unwrap();

    let WorkerFrame::AgentReport { report: Report::AccountLimits { limits, complete, gone }, .. } = &frame else {
        panic!("{frame:?}")
    };
    assert!(complete);
    assert_eq!(limits, &[models_week("Fable", 88, 9)]);
    assert!(gone.is_empty(), "a worker that names none");
    assert_eq!(frame::encode(&frame).unwrap(), [&line[..], b"\n"].concat());
}

#[test]
fn a_worker_that_says_a_limit_has_gone_names_it_and_keeps_its_form() {
    let line = br#"{"frame":"agent_report","session_id":"s","run":4,"report":{"report":"account_limits","limits":[],"gone":["credits"]}}"#;
    let frame: WorkerFrame = frame::decode(line).unwrap();

    let WorkerFrame::AgentReport { report: Report::AccountLimits { gone, complete, .. }, .. } = &frame else {
        panic!("{frame:?}")
    };
    assert_eq!((gone.as_slice(), *complete), (&["credits".into()][..], false));
    assert_eq!(frame::encode(&frame).unwrap(), [&line[..], b"\n"].concat());
}

/// A worker from before the open form says its limits as `limits`, which reads as a report this hub doesn't know.
#[test]
fn limits_said_over_fixed_windows_read_as_a_report_this_build_doesnt_know() {
    let line = br#"{"frame":"agent_report","session_id":"s","run":4,"report":{"report":"limits","limits":[{"window_minutes":10080,"used_percent":88}],"every_models_week":true}}"#;
    let frame: WorkerFrame = frame::decode(line).unwrap();

    assert!(matches!(frame, WorkerFrame::AgentReport { report: Report::Unknown, .. }), "{frame:?}");
}

#[test]
fn a_report_this_build_doesnt_know_reads_as_unknown() {
    let line =
        br#"{"frame":"agent_report","session_id":"s","run":4,"report":{"report":"weather","sky":"blue"},"seq":2}"#;
    let frame: WorkerFrame = frame::decode(line).unwrap();

    let WorkerFrame::AgentReport { report, seq, .. } = frame else { panic!("{frame:?}") };
    assert_eq!((report, seq), (Report::Unknown, Some(2)));
}

#[test]
fn what_a_worker_says_an_agent_is_writing_keeps_its_form() {
    let block = r#"{"index":0,"kind":"thinking","tool_name":null,"text":"Reading the"}"#;
    let message = format!(r#"{{"run":4,"message_id":"m","parent_tool_use_id":null,"blocks":[{block}]}}"#);
    let line = format!(r#"{{"frame":"agent_tail","session_id":"s","run":4,"tail":{{"messages":[{message}]}}}}"#);

    let read: WorkerFrame = frame::decode(line.as_bytes()).unwrap();

    let WorkerFrame::AgentTail { session_id, run, tail } = &read else { panic!("{read:?}") };
    assert_eq!((session_id.as_str(), *run), ("s", RunId::new(4)));
    assert_eq!(tail.messages[0].blocks[0].text, "Reading the");
    assert_eq!(frame::encode(&read).unwrap(), [line.as_bytes(), b"\n"].concat());
}

/// A tail leaves it out while the agent isn't trying one again.
#[test]
fn what_a_worker_says_of_a_request_tried_again_keeps_its_form() {
    let retrying = r#"{"attempt":2,"of":10,"status":503,"delay_ms":1204}"#;
    let line = format!(r#"{{"frame":"agent_retrying","session_id":"s","run":4,"retrying":{retrying}}}"#);
    let kept =
        format!(r#"{{"frame":"agent_tail","session_id":"s","run":4,"tail":{{"messages":[],"retrying":{retrying}}}}}"#);

    let read: WorkerFrame = frame::decode(line.as_bytes()).unwrap();
    let in_tail: WorkerFrame = frame::decode(kept.as_bytes()).unwrap();

    let WorkerFrame::AgentRetrying { run, retrying, .. } = &read else { panic!("{read:?}") };
    assert_eq!(*run, RunId::new(4));
    assert_eq!(
        (retrying.attempt, retrying.of, retrying.status, retrying.delay_ms),
        (2, Some(10), Some(503), Some(1_204))
    );
    assert_eq!(frame::encode(&read).unwrap(), [line.as_bytes(), b"\n"].concat());
    let WorkerFrame::AgentTail { tail, .. } = &in_tail else { panic!("{in_tail:?}") };
    assert_eq!(tail.retrying.as_ref(), Some(retrying));
    assert_eq!(frame::encode(&in_tail).unwrap(), [kept.as_bytes(), b"\n"].concat());
    let before: Tail = serde_json::from_str(r#"{"messages":[]}"#).unwrap();
    assert_eq!(before.retrying, None);
}

#[test]
fn the_worker_retention_fields_keep_their_form() {
    let fields = r#""pid":7,"hub_version":"a","protocol_version":4,"started_at_ms":1,"workers":4,"running_sessions":2,"clients":1,"on_demand":true"#;
    let now: HubStatus =
        serde_json::from_str(&format!(r#"{{{fields},"keeps_workers":true,"oldest_protocol_version":3}}"#)).unwrap();
    assert_eq!((now.keeps_workers, now.oldest_protocol_version), (true, Some(3)));
    let before: HubStatus = serde_json::from_str(&format!("{{{fields}}}")).unwrap();
    assert_eq!((before.keeps_workers, before.oldest_protocol_version), (false, None), "from a hub from before");
}
