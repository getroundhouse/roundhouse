//! Events a hub kept in its log in the form an earlier build wrote them, which every later hub and client has to read.

use protocol::capability::turns::OwnTurn;
use protocol::event::{Again, EventBody, FailureKind, RequestFailure, Started, TaskChange, TaskKind, TaskOutcome};
use protocol::model::{FollowEnd, Seq, Watching};

#[test]
fn a_goal_met_keeps_the_totals_the_agent_knew() {
    let stored = r#"{"type":"goal_met","objective":"Fix the build","used_tokens":42}"#;
    let body: EventBody = serde_json::from_str(stored).unwrap();
    let EventBody::GoalMet(goal) = &body else { panic!("{body:?}") };
    assert_eq!(goal.budget_tokens, None);
    assert_eq!(goal.used_seconds, None);
    assert_eq!(body.kind(), "goal_met");
    assert_eq!(serde_json::to_string(&body).unwrap(), stored);
}

/// A chat takes a start that says nothing of builds as not having been updated.
#[test]
fn an_agent_s_start_from_before_builds_were_recorded_says_nothing_of_them() {
    let before: EventBody = serde_json::from_str(r#"{"type":"agent_started","pid":7,"resumed":true}"#).unwrap();
    let EventBody::AgentStarted {
        login: None,
        pid: 7,
        resumed: true,
        build: None,
        previous_build: None,
        capabilities: None,
    } = before
    else {
        panic!("{before:?}");
    };
    let updated = EventBody::AgentStarted {
        login: None,
        pid: 7,
        resumed: true,
        build: Some("1.0.0".into()),
        previous_build: Some("0.9.0".into()),
        capabilities: None,
    };
    assert_eq!(
        serde_json::to_string(&updated).unwrap(),
        r#"{"type":"agent_started","pid":7,"resumed":true,"build":"1.0.0","previous_build":"0.9.0"}"#
    );
    let mut claims = protocol::capability::Capabilities::default();
    claims.prompts.steer = Some(protocol::capability::Claimed {});
    let claimed = EventBody::AgentStarted {
        login: None,
        pid: 7,
        resumed: false,
        build: None,
        previous_build: None,
        capabilities: Some(Box::new(claims)),
    };
    let stored = r#"{"type":"agent_started","pid":7,"resumed":false,"capabilities":{"conversation":{},"prompts":{"steer":{}},"output":{},"calls":{},"approvals":{},"asking":{},"settings":{},"turns":{},"context":{},"account":{},"background":{},"setup":{}}}"#;
    assert_eq!(serde_json::to_string(&claimed).unwrap(), stored, "a run's claims are kept where it started");
    assert_eq!(serde_json::from_str::<EventBody>(stored).unwrap(), claimed);
}

/// A subagent's end recorded before ends counted says nothing of it, and one that counts none is stored as those were.
#[test]
fn what_a_subagents_conversation_holds_keeps_the_form_and_the_kind_its_stored_under() {
    let stored = r#"{"type":"subagent_context","call":"toolu_1","tokens":37386}"#;
    let before = r#"{"type":"subagent_ended","call":"toolu_1","outcome":"finished","report":"Done."}"#;

    let holds: EventBody = serde_json::from_str(stored).unwrap();
    let ended: EventBody = serde_json::from_str(before).unwrap();

    assert_eq!(holds, EventBody::SubagentContext { subagent: "toolu_1".into(), tokens: 37_386 });
    assert_eq!(holds.kind(), "subagent_context");
    assert_eq!(serde_json::to_string(&holds).unwrap(), stored);
    let EventBody::SubagentEnded { context_tokens: None, .. } = &ended else { panic!("{ended:?}") };
    assert_eq!(serde_json::to_string(&ended).unwrap(), before);
    let counted = before.replace('}', r#","context_tokens":41020}"#);
    let EventBody::SubagentEnded { context_tokens: Some(41_020), .. } = serde_json::from_str(&counted).unwrap() else {
        panic!("{counted}");
    };
}

/// A change a later agent names reads as one this build doesn't know, so the line is still kept.
#[test]
fn a_change_to_a_task_keeps_the_form_and_the_kind_its_stored_under() {
    let stored = r#"{"type":"task_changed","task":"t1","change":"started"}"#;
    let later = r#"{"type":"task_changed","task":"t1","change":"something_newer"}"#;

    let changed: EventBody = serde_json::from_str(stored).unwrap();

    assert_eq!(
        changed,
        EventBody::TaskChanged { task: "t1".into(), change: TaskChange::Started, call: None, outcome: None }
    );
    assert_eq!(changed.kind(), "task_changed");
    assert_eq!(serde_json::to_string(&changed).unwrap(), stored);
    for (change, said) in
        [(TaskChange::Progressed, "progressed"), (TaskChange::Updated, "updated"), (TaskChange::Ended, "ended")]
    {
        assert_eq!(serde_json::to_value(change).unwrap(), said);
    }
    let EventBody::TaskChanged { change: TaskChange::Unknown, .. } = serde_json::from_str(later).unwrap() else {
        panic!("{later}")
    };
}

/// A kind of failure a later agent names reads as one nobody named, so the card is still drawn.
#[test]
fn a_failed_request_keeps_the_form_and_the_kind_its_stored_under() {
    let stored = r#"{"type":"request_failed","parent_tool_use_id":"toolu_1","failure":{"message":"You've reached your limit.","kind":"limit","resets_at_ms":1700000000000}}"#;
    let later = r#"{"type":"request_failed","failure":{"message":"Try again.","kind":"something_newer"}}"#;
    let bare = r#"{"type":"request_failed","failure":{"message":"Try again."}}"#;

    let failed: EventBody = serde_json::from_str(stored).unwrap();

    let failure = RequestFailure {
        http_status: None,
        message: "You've reached your limit.".into(),
        kind: FailureKind::Limit,
        resets_at_ms: Some(1_700_000_000_000),
    };
    assert_eq!(
        failed,
        EventBody::RequestFailed { subagent: Some("toolu_1".into()), failure, again: None, tries: Vec::new() }
    );
    assert_eq!(failed.kind(), "request_failed");
    assert_eq!(serde_json::to_string(&failed).unwrap(), stored);
    for line in [later, bare] {
        let EventBody::RequestFailed { subagent: None, failure, .. } = serde_json::from_str(line).unwrap() else {
            panic!("{line}")
        };
        assert_eq!((failure.kind, failure.resets_at_ms), (FailureKind::Unknown, None), "{line}");
    }
}

/// One stored without, as the agent sends it and as every failure was recorded before the hub said, repeats nothing.
#[test]
fn a_failed_request_that_repeats_the_one_before_keeps_the_form_its_stored_in() {
    let stored = r#"{"type":"request_failed","failure":{"message":"You've reached your limit.","kind":"limit"},"again":{"previous":12,"times":3}}"#;

    let failed: EventBody = serde_json::from_str(stored).unwrap();

    let failure = RequestFailure {
        http_status: None,
        message: "You've reached your limit.".into(),
        kind: FailureKind::Limit,
        resets_at_ms: None,
    };
    let again = Some(Again { previous: Seq::new(12), times: 3 });
    assert_eq!(failed, EventBody::RequestFailed { subagent: None, failure, again, tries: Vec::new() });
    assert_eq!(serde_json::to_string(&failed).unwrap(), stored);
}

/// How a later hub says a try started reads as one this build doesn't know, so the card still lists it.
#[test]
fn what_an_event_says_of_those_before_it_keeps_the_form_its_stored_in() {
    let mode = r#"{"type":"agent_mode","mode":{"unasked":"everything","beyond":"asks"},"from":{"unasked":"reads","beyond":"asks","plan":true}}"#;
    let failed = r#"{"type":"request_failed","failure":{"message":"Limited.","kind":"limit"},"tries":[{"from":3,"started":{"by":"prompt"},"at_ms":30},{"from":5,"started":{"by":"tasks","ended":[{"task":{"id":"b1","description":"Run the tests","kind":"command"},"outcome":"failed"}]},"at_ms":50},{"from":7,"started":{"by":"partway"},"at_ms":70},{"from":9,"started":{"by":"by_itself"},"at_ms":90}]}"#;
    let ended = r#"{"type":"turn_ended","outcome":"success","result":null,"reply":"m1"}"#;

    let read = |stored: &str| serde_json::from_str::<EventBody>(stored).unwrap();

    let (before, after) = (protocol::fixtures::plan_mode(), protocol::fixtures::full_access());
    assert_eq!(read(mode), EventBody::AgentMode { mode: after, from: Some(before) });
    for stored in [mode, failed] {
        assert_eq!(serde_json::to_string(&read(stored)).unwrap(), stored);
    }
    let EventBody::TurnEnded { reply, .. } = read(ended) else { panic!("{ended}") };
    assert_eq!(reply, Some("m1".into()));
    let EventBody::RequestFailed { tries, .. } = read(&failed.replace("by_itself", "timer")) else { panic!() };
    assert_eq!((tries.len(), &tries[3].started), (4, &Started::Unknown));
}

#[test]
fn a_notice_from_before_notices_were_a_subagents_is_the_agents_notice() {
    let before = r#"{"type":"notice","level":"info","message":"Set model to `opus`"}"#;

    let notice: EventBody = serde_json::from_str(before).unwrap();

    let EventBody::Notice { subagent: None, .. } = &notice else { panic!("{notice:?}") };
    assert_eq!(serde_json::to_string(&notice).unwrap(), before);
}

#[test]
fn a_turns_end_says_it_failed_on_a_request_only_when_it_did() {
    let older = r#"{"type":"turn_ended","outcome":"error","result":null}"#;

    let ended: EventBody = serde_json::from_str(older).unwrap();
    let failed: EventBody = serde_json::from_str(&older.replace('}', r#","request_failed":true}"#)).unwrap();

    let EventBody::TurnEnded { request_failed: false, .. } = &ended else { panic!("{ended:?}") };
    assert!(!serde_json::to_string(&ended).unwrap().contains("request_failed"));
    assert!(matches!(failed, EventBody::TurnEnded { request_failed: true, .. }), "{failed:?}");
}

/// A reason a later agent gives, and what a later hub's wait watched, read as ones this build doesn't know.
#[test]
fn a_turn_the_agent_started_by_itself_keeps_the_form_and_the_kind_its_stored_under() {
    let stored = r#"{"type":"own_turn","why":"task_ended","ended":[{"task":{"id":"b1","description":"Run the tests","kind":"command"},"outcome":"failed"},{"task":{"id":"k2","description":null,"kind":"wait","call":"toolu_2"},"outcome":"finished","wait":{"id":"w","watching":{"on":"branch","number":12,"until":"all_checks"},"ended":{"at_ms":9,"how":"checks_passed"}}}]}"#;
    let later = r#"{"type":"own_turn","why":"woke_from_a_dream"}"#;

    let own: EventBody = serde_json::from_str(stored).unwrap();

    let EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) = &own else { panic!("{own:?}") };
    let how = |kind, outcome| (kind, outcome);
    let read: Vec<_> = ended.iter().map(|ended| how(ended.task.kind, ended.outcome)).collect();
    assert_eq!(read, [how(TaskKind::Command, TaskOutcome::Failed), how(TaskKind::Wait, TaskOutcome::Finished)]);
    let wait_ended = ended[1].wait.as_ref().and_then(|wait| wait.ended).map(|ended| ended.how);
    assert_eq!(wait_ended, Some(FollowEnd::ChecksPassed));
    assert_eq!(own.kind(), "own_turn");
    assert_eq!(serde_json::to_string(&own).unwrap(), stored);
    let unknown = EventBody::OwnTurn(OwnTurn::Unknown);
    assert_eq!(serde_json::from_str::<EventBody>(later).unwrap(), unknown);
    let board = stored.replace(r#"{"on":"branch","number":12,"until":"all_checks"}"#, r#"{"on":"a_board","board":3}"#);
    let EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) = serde_json::from_str(&board).unwrap() else { panic!() };
    assert_eq!(ended[1].wait.as_ref().map(|wait| &wait.watching), Some(&Watching::Unknown));
}

#[test]
fn conversation_mode_turned_on_keeps_its_form() {
    let started = EventBody::ConversationStarted {
        device: protocol::model::ClientDevice { id: "d1".into(), name: "Mac Studio".into() },
    };
    let stored = r#"{"type":"conversation_started","device":{"id":"d1","name":"Mac Studio"}}"#;
    assert_eq!(serde_json::to_string(&started).unwrap(), stored);
    assert_eq!(serde_json::from_str::<EventBody>(stored).unwrap(), started);
}

#[test]
fn a_command_on_a_connected_computer_keeps_the_form_and_the_kind_its_stored_under() {
    use protocol::computer::Refusal;
    use protocol::event::CommandEnd;
    use protocol::fixtures::on_computer;

    let command = on_computer("c1", "studio", "make");
    let refused = CommandEnd::Refused { refusal: Refusal::Declined };
    let ended = |end| format!(r#"{{"type":"command_ended","id":"c1","end":{end},"printed":{{}}}}"#);
    for (kind, body, stored) in [
        (
            "command_asked",
            command.asked(),
            r#"{"type":"command_asked","id":"c1","on":{"id":"studio","name":"studio"},"command":"make"}"#.to_owned(),
        ),
        (
            "command_started",
            command.started(),
            r#"{"type":"command_started","id":"c1","folder":"/Users/ada"}"#.to_owned(),
        ),
        (
            "command_ended",
            command.exited(2, "one", "two"),
            r#"{"type":"command_ended","id":"c1","end":{"how":"exited","status":2},"printed":{"stdout":"one","stderr":"two"}}"#
                .to_owned(),
        ),
        ("command_ended", command.ended(refused), ended(r#"{"how":"refused","refusal":"declined"}"#)),
        ("command_ended", command.ended(CommandEnd::Lost { started: true }), ended(r#"{"how":"lost","started":true}"#)),
    ] {
        assert_eq!(body.kind(), kind);
        assert_eq!(serde_json::to_string(&body).unwrap(), stored);
        assert_eq!(serde_json::from_str::<EventBody>(&stored).unwrap(), body);
    }
    let later: EventBody = serde_json::from_str(&ended(r#"{"how":"evicted","by":"it"}"#)).unwrap();
    assert_eq!(later, command.ended(CommandEnd::Unknown));
}

#[test]
fn earlier_readers_can_ignore_skipped_images_and_still_read_the_saved_ones() {
    use protocol::attachment::{Attachment, MediaType};
    use protocol::event::{ContentBlock, LinkedImage, SkippedImage};

    let attachment = Attachment { id: "shot".into(), name: "a.png".into(), media_type: MediaType::Png, size_bytes: 70 };
    let saved = LinkedImage { address: "/a.png".into(), attachment };
    let skipped = SkippedImage { address: "/b.png".into(), message: "b.png wasn't found".into() };
    let mut block = ContentBlock::Text {
        text: "![b](/b.png) ![a](/a.png)".into(),
        images: vec![saved],
        skipped_images: vec![skipped],
    };
    let before = r#"{"type":"text","text":"![b](/b.png) ![a](/a.png)","images":[{"address":"/a.png","attachment":{"id":"shot","name":"a.png","media_type":"image/png","size_bytes":70}}]}"#;
    let now = r#"{"type":"text","text":"![b](/b.png) ![a](/a.png)","images":[{"address":"/a.png","attachment":{"id":"shot","name":"a.png","media_type":"image/png","size_bytes":70}}],"skipped_images":[{"address":"/b.png","message":"b.png wasn't found"}]}"#;

    super::keeps_its_form(&block, now);
    let ContentBlock::Text { skipped_images, .. } = &mut block else { unreachable!() };
    skipped_images.clear();
    super::keeps_its_form(&block, before);
}

#[test]
fn an_older_reader_still_sees_the_task_end_when_the_worker_names_the_call_and_outcome() {
    #[derive(serde::Deserialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum Earlier {
        TaskChanged { task: protocol::model::TaskId, change: TaskChange },
    }

    let event = EventBody::TaskChanged {
        task: "t1".into(),
        change: TaskChange::Ended,
        call: Some("c1".into()),
        outcome: Some(TaskOutcome::Failed),
    };
    let json = serde_json::to_string(&event).unwrap();
    assert_eq!(serde_json::from_str::<EventBody>(&json).unwrap(), event);
    let Earlier::TaskChanged { task, change } = serde_json::from_str(&json).unwrap();
    assert_eq!((task.as_str(), change), ("t1", TaskChange::Ended));
}

#[test]
fn the_hub_reads_a_task_ending_from_either_worker() {
    use protocol::worker::WorkerFrame;

    let mut frame = serde_json::json!({
        "frame":"agent_event", "session_id":"s", "run":1,
        "body":{"type":"task_changed","task":"t","change":"ended"}
    });
    for expected in [None, Some(TaskOutcome::Stopped)] {
        let received: WorkerFrame = serde_json::from_value(frame.clone()).unwrap();
        let WorkerFrame::AgentEvent { body: EventBody::TaskChanged { call, outcome, .. }, .. } = &received else {
            panic!()
        };
        assert_eq!(*outcome, expected);
        assert_eq!(*call, expected.map(|_| "c".into()));
        assert_eq!(serde_json::to_value(received).unwrap(), frame);
        frame["body"]["call"] = serde_json::json!("c");
        frame["body"]["outcome"] = serde_json::json!("stopped");
    }
}
