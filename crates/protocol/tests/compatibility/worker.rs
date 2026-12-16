use protocol::frame;
use protocol::model::{
    Follow, FollowEnd, FollowEnded, FollowNews, FollowOf, FollowUntil, Local, OwnPullRequest, PullRequestFollow,
    PullRequestNumber, PullRequestSelection, ToldBy,
};
use protocol::worker::{
    AskAnswer, AskId, AskOutcome, AskReply, CancelWait, FollowAnswer, PrepareWorkspace, PullRequestAnswer,
    PullRequestWaitUntil, ReadWait, RepoSource, Request as _, RestoreWorkspace, ServeTools, StartFollow, StopFollow,
    ToWorker, ToolsServing, WaitAnswer, WorkerAsk, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest,
    WorkerResponse, WorkspaceReady, WorktreeFolder, WorktreeThere, WorktreeThereReply,
};

use super::every_facet::{EVERY_FACET, every_facet};

#[test]
fn what_a_worker_asks_and_what_its_hub_answers_keep_their_form() {
    let ask =
        WorkerFrame::Ask { operation_id: None, id: AskId::new(3), session_id: "s".into(), ask: WorkerAsk::PullRequest };
    let written = frame::encode(&ask).unwrap();
    assert_eq!(written, b"{\"frame\":\"ask\",\"id\":3,\"session_id\":\"s\",\"ask\":{\"method\":\"pull_request\"}}\n");
    assert_eq!(frame::decode::<WorkerFrame>(&written).unwrap(), ask, "and it's read the way it's written");

    let answer = br#"{"answer":3,"response":{"result":"pull_request","pull_request":null}}"#;
    let ToWorker::Answer(answered) = ToWorker::decode(answer).unwrap() else {
        panic!("an answer reads as an answer");
    };
    assert_eq!(
        answered,
        AskAnswer {
            answer: AskId::new(3),
            outcome: AskOutcome::Response(AskReply::PullRequest(PullRequestAnswer { pull_request: None }))
        }
    );
    assert_eq!(serde_json::to_vec(&answered).unwrap(), answer, "and it's written the way it's read");
    let found = OwnPullRequest { pull_request: every_facet(), local: Local { uncommitted: 1, ahead: 2, behind: 0 } };
    let answered = AskAnswer {
        answer: AskId::new(4),
        outcome: AskOutcome::Response(AskReply::PullRequest(PullRequestAnswer { pull_request: Some(found) })),
    };
    let answer = format!(
        r#"{{"answer":4,"response":{{"result":"pull_request","pull_request":{{"pull_request":{EVERY_FACET},"local":{{"uncommitted":1,"ahead":2,"behind":0}}}}}}}}"#
    );
    assert_eq!(serde_json::to_string(&answered).unwrap(), answer, "a pull request found, in every facet");
    let ToWorker::Answer(read) = ToWorker::decode(answer.as_bytes()).unwrap() else { panic!("an answer") };
    assert_eq!(read, answered);

    let serving: WorkerCall = frame::decode(br#"{"id":5,"request":{"method":"serve_tools","port":50123}}"#).unwrap();
    assert_eq!(serving.request, WorkerRequest::ServeTools(ServeTools { port: Some(50_123) }));
    let reply: WorkerFrame =
        frame::decode(br#"{"frame":"reply","id":5,"response":{"result":"tools_serving","port":50123}}"#).unwrap();
    assert_eq!(
        reply,
        WorkerFrame::Reply {
            id: 5,
            outcome: WorkerOutcome::Response(WorkerResponse::ToolsServing(ToolsServing { port: 50_123 }))
        }
    );
}

#[test]
fn an_ask_with_no_fields_reads_with_fields_it_doesnt_know() {
    let newer: WorkerAsk = serde_json::from_str(r#"{"method":"pull_request","newer":1}"#).unwrap();
    assert_eq!(newer, WorkerAsk::PullRequest);
}

#[test]
fn what_a_worker_asks_of_a_wait_and_its_hubs_answer_keep_their_form() {
    let keeps_its_form = |ask: WorkerAsk, wire: &str| {
        assert_eq!(serde_json::to_string(&ask).unwrap(), wire);
        assert_eq!(serde_json::from_str::<WorkerAsk>(wire).unwrap(), ask);
    };
    keeps_its_form(WorkerAsk::Wait(ReadWait { wait: "w".into() }), r#"{"method":"wait","wait":"w"}"#);
    keeps_its_form(WorkerAsk::CancelWait(CancelWait { wait: "w".into() }), r#"{"method":"cancel_wait","wait":"w"}"#);

    let answer = br#"{"answer":4,"response":{"result":"wait","wait":{"id":"w","session_id":"s","workspace_id":"v","started_at_ms":5,"ended":{"at_ms":9,"how":"merged"},"kind":"pull_requests","number":12,"until":"done"},"pull_request":null}}"#;
    let wait = Follow {
        id: "w".into(),
        session_id: "s".into(),
        workspace_id: "v".into(),
        call: None,
        started_at_ms: 5,
        ended: Some(FollowEnded { at_ms: 9, how: FollowEnd::Merged }),
        told_by: ToldBy::Task,
        of: FollowOf::PullRequests(PullRequestFollow { number: 12, until: FollowUntil::Done, watch: None }),
    };
    let ToWorker::Answer(answered) = ToWorker::decode(answer).unwrap() else {
        panic!("an answer reads as an answer");
    };
    assert_eq!(
        answered,
        AskAnswer {
            answer: AskId::new(4),
            outcome: AskOutcome::Response(AskReply::Wait(WaitAnswer { wait, pull_request: None }))
        }
    );
    assert_eq!(serde_json::to_vec(&answered).unwrap(), answer, "and it's written the way it's read");
}

/// A worker follows with these, and an older one waits with those above.
#[test]
fn what_a_worker_asks_of_a_follow_keeps_its_form() {
    let keeps_its_form = |ask: WorkerAsk, wire: &str| {
        assert_eq!(serde_json::to_string(&ask).unwrap(), wire);
        assert_eq!(serde_json::from_str::<WorkerAsk>(wire).unwrap(), ask);
    };
    let numbers = |numbers: &[u64]| {
        let numbers = numbers.iter().map(|number| PullRequestNumber::try_from(*number).unwrap()).collect::<Vec<_>>();
        PullRequestSelection::try_from(numbers).unwrap()
    };
    let start = StartFollow {
        pull_requests: numbers(&[6, 7]),
        until: PullRequestWaitUntil::RequiredChecks,
        timeout_seconds: Some(600),
        call: Some("toolu_1".into()),
        key: "toolu_1".into(),
    };
    keeps_its_form(
        WorkerAsk::StartFollow(start),
        r#"{"method":"start_follow","pull_requests":[6,7],"until":"required_checks","timeout_seconds":600,"call":"toolu_1","key":"toolu_1"}"#,
    );
    let bare = StartFollow {
        pull_requests: numbers(&[7]),
        until: PullRequestWaitUntil::Merged,
        timeout_seconds: None,
        call: None,
        key: "k".into(),
    };
    keeps_its_form(
        WorkerAsk::StartFollow(bare),
        r#"{"method":"start_follow","pull_requests":[7],"until":"merged","key":"k"}"#,
    );
    keeps_its_form(
        WorkerAsk::StopFollow(StopFollow { follow: "f".into() }),
        r#"{"method":"stop_follow","follow":"f"}"#,
    );
}

/// An older hub sends no `earlier`, which reads as a follow it just started.
#[test]
fn a_hubs_answer_to_a_follow_keeps_its_form() {
    let answer = br#"{"answer":4,"response":{"result":"follow","follow":{"id":"f","session_id":"s","workspace_id":"v","started_at_ms":5,"told_by":"queue","kind":"pull_requests","number":7,"until":"required_checks"},"already":[{"happened":"draft","pull_request":7}]}}"#;
    let follow = Follow {
        id: "f".into(),
        session_id: "s".into(),
        workspace_id: "v".into(),
        call: None,
        started_at_ms: 5,
        ended: None,
        told_by: ToldBy::Queue,
        of: FollowOf::PullRequests(PullRequestFollow { number: 7, until: FollowUntil::RequiredChecks, watch: None }),
    };
    let ToWorker::Answer(answered) = ToWorker::decode(answer).unwrap() else {
        panic!("an answer reads as an answer");
    };
    let already = vec![FollowNews::Draft { pull_request: PullRequestNumber::try_from(7).unwrap() }];
    let started = FollowAnswer { follow, already, earlier: None };
    let outcome = AskOutcome::Response(AskReply::Follow(started.clone()));
    assert_eq!(answered, AskAnswer { answer: AskId::new(4), outcome });
    assert_eq!(serde_json::to_vec(&answered).unwrap(), answer, "and it's written the way it's read");

    // The same follow, which the chat was following until it merged, as a hub that changed it answers.
    let changed = br#"{"answer":5,"response":{"result":"follow","follow":{"id":"f","session_id":"s","workspace_id":"v","started_at_ms":5,"told_by":"queue","kind":"pull_requests","number":7,"until":"required_checks"},"already":[{"happened":"draft","pull_request":7}],"earlier":"merged"}}"#;
    let ToWorker::Answer(answered) = ToWorker::decode(changed).unwrap() else {
        panic!("an answer reads as an answer");
    };
    let outcome =
        AskOutcome::Response(AskReply::Follow(FollowAnswer { earlier: Some(FollowUntil::Merged), ..started }));
    assert_eq!(answered, AskAnswer { answer: AskId::new(5), outcome });
    assert_eq!(serde_json::to_vec(&answered).unwrap(), changed, "and it's written the way it's read");
}

#[test]
fn a_branch_keeps_its_form_in_what_a_hub_and_its_worker_send() {
    let keeps_its_form = |call: WorkerCall, line: &str| {
        assert_eq!(String::from_utf8(frame::encode(&call).unwrap()).unwrap(), format!("{line}\n"));
        assert_eq!(frame::decode::<WorkerCall>(line.as_bytes()).unwrap(), call);
    };
    let prepare = WorkerRequest::PrepareWorkspace(PrepareWorkspace {
        repo_name: "r".into(),
        source: RepoSource::Checkout { path: "/r".into() },
        workspace_name: "aspen".into(),
        branch: "aspen".into(),
        base_ref: Some("origin/main".into()),
        folder: WorktreeFolder::Workspace,
    });
    keeps_its_form(
        WorkerCall { id: 1, request: prepare },
        r#"{"id":1,"request":{"method":"prepare_workspace","repo_name":"r","source":{"kind":"checkout","path":"/r"},"workspace_name":"aspen","branch":"aspen","base_ref":"origin/main"}}"#,
    );
    let restore = WorkerRequest::RestoreWorkspace(RestoreWorkspace {
        source: RepoSource::Checkout { path: "/r".into() },
        path: "/w".into(),
        branch: "birch".into(),
        archived: None,
    });
    keeps_its_form(
        WorkerCall { id: 2, request: restore },
        r#"{"id":2,"request":{"method":"restore_workspace","source":{"kind":"checkout","path":"/r"},"path":"/w","branch":"birch"}}"#,
    );

    keeps_its_form(
        WorkerCall { id: 4, request: WorktreeThere { path: "/w".into() }.into_request() },
        r#"{"id":4,"request":{"method":"worktree_there","path":"/w"}}"#,
    );
    let there: WorkerFrame =
        frame::decode(br#"{"frame":"reply","id":4,"response":{"result":"worktree_there","there":true}}"#).unwrap();
    let WorkerFrame::Reply {
        outcome: WorkerOutcome::Response(WorkerResponse::WorktreeThere(WorktreeThereReply { there })),
        ..
    } = there
    else {
        panic!("{there:?}");
    };
    assert!(there);

    let ready: WorkerFrame = frame::decode(
        br#"{"frame":"reply","id":1,"response":{"result":"workspace_ready","path":"/w","branch":"aspen","base_ref":"origin/main"}}"#,
    )
    .unwrap();
    let status: WorkerFrame = frame::decode(
        br#"{"frame":"reply","id":3,"response":{"result":"git_status","branch":"birch","head":null,"ahead":0,"behind":0,"files":[]}}"#,
    )
    .unwrap();

    let WorkerFrame::Reply {
        outcome: WorkerOutcome::Response(WorkerResponse::WorkspaceReady(WorkspaceReady { branch, .. })),
        ..
    } = ready
    else {
        panic!("{ready:?}");
    };
    assert_eq!(branch.as_str(), "aspen");
    let WorkerFrame::Reply { outcome: WorkerOutcome::Response(WorkerResponse::GitStatus(status)), .. } = status else {
        panic!("{status:?}");
    };
    assert_eq!(status.branch, Some("birch".into()));
}

#[test]
fn the_worker_relays_the_original_mcp_request_with_optional_question_authority() {
    use protocol::mcp::{Headers, Response, Said};
    use protocol::worker::{ForwardMcp, ReadToolFiles, ToolFileKind, ToolFiles};

    use super::worker_calls::{answered, asked};

    let headers = Headers { version: Said::Value("v".into()), method: Said::Nothing, name: Said::Unreadable };
    let request = ForwardMcp { question_run: None, key: "k".into(), headers, body: "{}".into() };
    super::keeps_its_form(
        &WorkerAsk::ForwardMcp(request.clone()),
        r#"{"method":"forward_mcp","key":"k","headers":{"version":{"value":"v"},"method":"nothing","name":"unreadable"},"body":"{}"}"#,
    );
    super::keeps_its_form(
        &WorkerAsk::ForwardMcp(ForwardMcp { question_run: Some(protocol::model::RunId::new(4)), ..request }),
        r#"{"method":"forward_mcp","key":"k","headers":{"version":{"value":"v"},"method":"nothing","name":"unreadable"},"question_run":4,"body":"{}"}"#,
    );
    super::keeps_its_form(&AskReply::Mcp(Response { status: 202, body: None }), r#"{"result":"mcp","status":202}"#);
    let files = |kind| {
        WorkerRequest::ReadToolFiles(ReadToolFiles {
            session_id: "s".into(),
            key: "k".into(),
            paths: vec!["a".into()],
            kind,
        })
    };
    asked(
        files(ToolFileKind::Required),
        r#"{"method":"read_tool_files","session_id":"s","key":"k","paths":["a"],"kind":"required"}"#,
    );
    asked(
        files(ToolFileKind::AvailableMedia),
        r#"{"method":"read_tool_files","session_id":"s","key":"k","paths":["a"],"kind":"available_media"}"#,
    );
    answered(WorkerResponse::ToolFiles(ToolFiles::default()), r#"{"result":"tool_files","files":[]}"#);
}
