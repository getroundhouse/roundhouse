use protocol::fixtures;
use protocol::model::WorkName;
use protocol::worker::{
    BrowserAnswer, BrowserTool, CreateWorktree, NewWorktreeOn, PullRequestAnswer, ReadPullRequest, ReadWait,
    RemoveWorktree, UseBrowser, UseComputer, WorktreeCreated, WorktreeRemoved,
};
use telemetry_sdk::testing::Logs;

use super::*;

fn asks() -> (Asks, mpsc::Receiver<QueuedAsk>) {
    let (frames, sent) = mpsc::channel(8);
    (Asks::new(frames), sent)
}

#[test]
fn either_mcp_version_leaves_time_for_a_person_to_review_a_project_change() {
    use protocol::fixtures::mcp;
    use protocol::worker::{ForwardMcp, PROJECT_REVIEW, WorkerAsk};
    use serde_json::json;

    let (asks, _) = asks();
    for name in ["get_project", "update_project"] {
        let params = json!({"name":name,"arguments":{}});
        for (headers, body) in [
            (mcp::said(), mcp::body("tools/call", &params)),
            (mcp::headers("tools/call", Some(name)), mcp::request("tools/call", &params)),
        ] {
            let call =
                ForwardMcp { question_run: None, headers, body: String::from_utf8(body).unwrap(), key: "tool".into() };
            let wait = asks.patience_for(&WorkerAsk::ForwardMcp(call));
            assert_eq!(wait, if name == "update_project" { asks.patience + PROJECT_REVIEW } else { asks.patience });
        }
    }
}

async fn asked(sent: &mut mpsc::Receiver<QueuedAsk>) -> AskId {
    match sent.recv().await.map(|queued| queued.frame) {
        Some(WorkerFrame::Ask { id, .. }) => id,
        other => panic!("expected an ask, got {other:?}"),
    }
}

fn none() -> AskOutcome {
    AskOutcome::Response(AskReply::PullRequest(PullRequestAnswer { pull_request: None }))
}

#[tokio::test]
async fn an_answer_reaches_the_ask_it_names() {
    let (asks, mut sent) = asks();
    let first = asks.ask("s".into(), ReadPullRequest);
    let second = asks.ask("t".into(), ReadPullRequest);
    let answering = async {
        let (a, b) = (asked(&mut sent).await, asked(&mut sent).await);
        asks.answer(AskAnswer { answer: b, outcome: AskOutcome::Error(ApiError::new(ErrorCode::NotFound, "no")) });
        asks.answer(AskAnswer { answer: a, outcome: none() });
    };

    let (first, second, ()) = tokio::join!(first, second, answering);

    assert_eq!(first.unwrap(), PullRequestAnswer { pull_request: None });
    assert_eq!(second.unwrap_err().code, ErrorCode::NotFound);
}

/// The log says which kind came, but not what was in it, which can be what someone wrote.
#[tokio::test]
async fn an_answer_of_another_kind_than_the_ask_names_fails_where_its_read_and_is_logged_by_its_kind() {
    let logs = Logs::capture();
    let (asks, mut sent) = asks();
    let waiting = asks.ask("s".into(), ReadWait { wait: "w".into() });
    let created = WorktreeCreated {
        worktree: fixtures::child_worktree("x"),
        commit: "abc".into(),
        copied: vec![],
        warnings: vec!["couldn't copy quokka.env".to_string()],
    };
    let answering = async {
        let id = asked(&mut sent).await;
        let outcome = AskOutcome::Response(AskReply::WorktreeCreated(created));
        asks.answer(AskAnswer { answer: id, outcome });
    };

    let (waiting, ()) = tokio::join!(waiting, answering);

    assert_eq!(waiting.unwrap_err().code, ErrorCode::Internal);
    let events = logs.events();
    let [event] = events.as_slice() else { panic!("{events:#?}") };
    assert_eq!(
        (&event["event"], &event["fields"]["answered"]),
        (&"ask.answered_otherwise".into(), &"worktree_created".into())
    );
    assert!(!logs.text().contains("quokka"), "{}", logs.text());
}

#[tokio::test]
async fn an_ask_fails_once_the_hub_has_gone_and_so_does_one_after() {
    let (asks, mut sent) = asks();
    let waiting = asks.ask("s".into(), ReadPullRequest);
    let closing = async {
        asked(&mut sent).await;
        asks.close();
    };

    let (waiting, ()) = tokio::join!(waiting, closing);

    assert_eq!(waiting.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(asks.ask("s".into(), ReadPullRequest).await.unwrap_err().code, ErrorCode::Unavailable);
}

#[tokio::test]
async fn a_hub_that_never_answers_is_given_up_on() {
    let (frames, _sent) = mpsc::channel(8);
    let asks = Asks::waiting_at_most(Duration::from_millis(10), frames);

    let error = asks.ask("s".into(), ReadPullRequest).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(asks.pending.lock().as_ref().is_some_and(|p| p.waiting.is_empty()), "it isn't waited for any more");
}

/// A chat's first call asks, then starts its helper and waits for its action, all inside the 60 seconds Claude gives
/// a tool call, as `docs/reference/claude-cli.md` says, so the agent hears why it failed.
#[tokio::test(start_paused = true)]
async fn an_ask_to_use_the_computer_is_given_up_on_in_time_for_a_first_call_to_end_inside_claudes_limit() {
    let (asks, _sent) = asks();
    let started = tokio::time::Instant::now();

    let error = asks.ask("s".into(), UseComputer {}).await.unwrap_err();
    let waited = started.elapsed();

    assert_eq!(error.code, ErrorCode::Unavailable);
    let computer::Limits { start, action, .. } = computer::Limits::PRODUCT;
    assert!(waited + start + action < Duration::from_mins(1), "{waited:?} + {start:?} + {action:?}");
}

/// Each is still waited for once two other asks, one after the other, have each been given up on.
#[tokio::test]
async fn an_ask_for_a_worktree_or_the_browser_is_waited_for_longer_than_the_rest() {
    let (frames, mut sent) = mpsc::channel(8);
    let asks = Asks::waiting_at_most(Duration::from_millis(20), frames);
    let name = WorkName::try_from("x".to_string()).unwrap();
    let on = NewWorktreeOn::NewBranch { name, base: None };
    let made = || WorktreeCreated {
        worktree: fixtures::child_worktree("x"),
        commit: "abc".into(),
        copied: vec![],
        warnings: vec![],
    };
    let removed = || WorktreeRemoved { worktree: fixtures::child_worktree("x"), last: None };
    let making = asks.ask("s".into(), CreateWorktree { on, key: "k".into() });
    let removing = asks.ask("s".into(), RemoveWorktree { path: "/c".into(), force: false });
    let browsing = asks.ask("s".into(), UseBrowser { tool: BrowserTool::TakeScreenshot, key: None });
    let answering = async {
        let (adding, taking, looking) = (asked(&mut sent).await, asked(&mut sent).await, asked(&mut sent).await);
        let first = asks.ask("s".into(), ReadPullRequest).await;
        let second = asks.ask("s".into(), ReadPullRequest).await;
        asks.answer(AskAnswer { answer: adding, outcome: AskOutcome::Response(AskReply::WorktreeCreated(made())) });
        asks.answer(AskAnswer { answer: taking, outcome: AskOutcome::Response(AskReply::WorktreeRemoved(removed())) });
        let shown = AskReply::Browser(BrowserAnswer::said("shown"));
        asks.answer(AskAnswer { answer: looking, outcome: AskOutcome::Response(shown) });
        (first, second)
    };

    let (made, removed, shown, (first, second)) = tokio::join!(making, removing, browsing, answering);

    assert_eq!(first.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(second.unwrap_err().code, ErrorCode::Unavailable);
    assert!(made.is_ok() && removed.is_ok() && shown.is_ok(), "{made:?} {removed:?} {shown:?}");
}

#[tokio::test]
async fn an_ask_nobody_waits_for_any_more_is_forgotten() {
    let (asks, mut sent) = asks();
    let mut waiting = Box::pin(asks.ask("s".into(), ReadPullRequest));
    tokio::select! {
        biased;
        _ = &mut waiting => panic!("nothing answered it"),
        id = asked(&mut sent) => assert_eq!(id, AskId::new(1)),
    }

    drop(waiting);

    assert!(asks.pending.lock().as_ref().is_some_and(|p| p.waiting.is_empty()));
}

/// It's asked again as when a hub goes, by restarting, before it has answered, or before it heard the ask at all.
#[tokio::test]
async fn an_ask_still_waiting_is_asked_again_and_only_its_first_answer_is_taken() {
    let (asks, mut sent) = asks();
    let waiting = asks.ask("s".into(), ReadPullRequest);
    let next_hub = async {
        let first = asked(&mut sent).await;
        asks.ask_again(None, false).await;
        let again = waiting::task::for_signal("ask to be asked again", asked(&mut sent)).await;
        assert_eq!(again, first, "the same ask, by the same ID");
        asks.answer(AskAnswer { answer: again, outcome: none() });
        asks.answer(AskAnswer { answer: first, outcome: AskOutcome::Error(ApiError::new(ErrorCode::NotFound, "no")) });
    };

    let (waiting, ()) = tokio::join!(waiting, next_hub);

    assert_eq!(waiting.unwrap(), PullRequestAnswer { pull_request: None });
    asks.ask_again(None, false).await;
    assert!(sent.try_recv().is_err(), "nothing is left to ask once it's answered");
}

/// A fresh hub can't tell whether the last one did it.
#[tokio::test]
async fn reconnecting_asks_again_only_for_what_can_be_done_twice() {
    use protocol::fixtures::mcp;
    use protocol::worker::{Ask as _, ForwardMcp, WorkerAsk};
    use serde_json::json;

    let tool = |name: &str| {
        let body = String::from_utf8(mcp::body("tools/call", &json!({ "name": name, "arguments": {} }))).unwrap();
        ForwardMcp { question_run: None, headers: mcp::said(), body, key: "k".into() }.into_ask()
    };
    let outcome = async |ask: WorkerAsk| {
        let (asks, mut sent) = asks();
        let reconnect = async {
            asked(&mut sent).await;
            asks.ask_again(None, true).await;
            let again = sent.try_recv().is_ok();
            asks.close();
            again
        };
        let (heard, again) = tokio::join!(biased; asks.reply_to("s".into(), ask, None), reconnect);
        assert_eq!(matches!(heard, Err(pending::Unheard::Uncertain)), !again);
        again
    };

    for changes in [
        UseBrowser { tool: BrowserTool::PressKey { key: "Enter".into() }, key: Some("op".into()) }.into_ask(),
        RemoveWorktree { path: "/child".into(), force: true }.into_ask(),
        tool("run_on_computer"),
    ] {
        assert!(!outcome(changes.clone()).await, "asked again: {changes:?}");
    }
    assert!(outcome(tool("get_computer_command")).await);
}

#[tokio::test]
async fn a_durable_ask_keeps_its_operation_id_and_stops_at_a_downgrade() {
    use protocol::model::{PullRequestNumber, PullRequestSelection};
    use protocol::worker::{PullRequestWaitUntil, StartFollow};
    let (asks, mut sent) = asks();
    asks.ask_again(None, true).await;
    let ask = StartFollow {
        pull_requests: PullRequestSelection::try_from(vec![PullRequestNumber::try_from(7).unwrap()]).unwrap(),
        until: PullRequestWaitUntil::Merged,
        timeout_seconds: None,
        call: None,
        key: "once".into(),
    };
    let sending = asks.heard("s".into(), ask);
    let reconnect = async {
        let original = sent.recv().await.unwrap().frame;
        let WorkerFrame::Ask { operation_id: Some(ref key), .. } = original else { panic!("missing operation") };
        assert_eq!(key.as_str(), "once");
        asks.ask_again(None, true).await;
        assert_eq!(sent.try_recv().unwrap().frame, original);
        asks.ask_again(None, false).await;
        assert!(sent.try_recv().is_err());
    };
    let (answer, ()) = tokio::join!(biased; sending, reconnect);
    assert!(matches!(answer, Err(pending::Unheard::Uncertain)));
}

#[tokio::test]
async fn a_click_still_in_the_queue_cannot_reach_the_next_hub() {
    let (asks, mut queued) = asks();
    let outbox = crate::serve::Outbox::default();
    let (first, _old) = mpsc::channel(8);
    outbox.attach(first, true).await;
    asks.ask_again(outbox.connection().await, true).await;
    let click = UseBrowser { tool: BrowserTool::PressKey { key: "Enter".into() }, key: Some("op".into()) };
    let sending = asks.heard("s".into(), click);
    let reconnect = async {
        // The forwarder hasn't drained the original ask when the older hub takes over.
        assert_eq!(queued.len(), 1);
        outbox.detach().await;
        let (second, mut received) = mpsc::channel(8);
        outbox.attach(second, true).await;
        asks.ask_again(outbox.connection().await, false).await;
        queued.try_recv().unwrap().send(&outbox).await;
        assert!(received.try_recv().is_err());
        assert!(queued.try_recv().is_err());
    };
    let (answer, ()) = tokio::join!(biased; sending, reconnect);
    assert!(matches!(answer, Err(pending::Unheard::Uncertain)));
}

#[tokio::test(start_paused = true)]
async fn only_the_call_transferring_files_gets_more_time_and_a_reconnect_cannot_extend_it_again() {
    use std::path::Path;

    use protocol::worker::{ForwardMcp, ReadToolFiles, TOOL_FILE_TRANSFER, ToolFileKind};

    let (asks, mut sent) = asks();
    let start = tokio::time::Instant::now();
    let call = async |key: &str| {
        let request = ForwardMcp {
            question_run: None,
            headers: protocol::fixtures::mcp::said(),
            body: "{}".into(),
            key: key.into(),
        };
        let result = asks.forward("s".into(), Path::new("/worktree"), request).await;
        assert!(matches!(result, Err(pending::Unheard::Late(_))));
        start.elapsed()
    };
    let (done, plain_expired) = tokio::sync::oneshot::channel();
    let plain = async {
        let elapsed = call("plain").await;
        done.send(()).unwrap();
        elapsed
    };
    let hub = async {
        asked(&mut sent).await;
        asked(&mut sent).await;
        let request = ReadToolFiles {
            session_id: "s".into(),
            key: "files".into(),
            paths: vec!["a".into()],
            kind: ToolFileKind::Required,
        };
        assert_eq!(asks.tool_worktree(&request).as_deref(), Some(Path::new("/worktree")));
        plain_expired.await.unwrap();
        asks.ask_again(None, true).await;
        assert!(sent.try_recv().is_ok());
        assert!(sent.try_recv().is_err(), "only the file transfer is still waiting");
        assert!(asks.tool_worktree(&request).is_some());
    };

    let (plain, files, ()) = tokio::join!(plain, call("files"), hub);

    assert_eq!(plain, asks.patience);
    assert_eq!(files, asks.patience + TOOL_FILE_TRANSFER);
}

#[tokio::test(start_paused = true)]
async fn retrying_a_renewal_keeps_the_first_answer_id_and_only_the_deadline_means_timeout() {
    use protocol::event::diagnostic::LoginError;
    use protocol::model::{LoginToken, RunId};
    use protocol::worker::{RenewAgentLogin, RenewedLogin};

    let (asks, mut sent) = asks();
    let renew = || {
        asks.renew_login(
            "s".into(),
            RenewAgentLogin { attempt: Some(7), run: RunId::new(2), previous: LoginToken::new("a"), can_reuse: true },
        )
    };
    let retry = async {
        let id = asked(&mut sent).await;
        asks.ask_again(None, false).await;
        assert_eq!(asked(&mut sent).await, id);
        for supply in [801, 513] {
            let reply = RenewedLogin { token: LoginToken::new("b"), supply: Some(supply) };
            asks.answer(AskAnswer { answer: id, outcome: AskOutcome::Response(AskReply::AgentLogin(reply)) });
        }
    };
    let (result, ()) = tokio::join!(renew(), retry);
    assert_eq!(result.unwrap().supply, Some(801));

    let refuse = async {
        let answer = asked(&mut sent).await;
        asks.answer(AskAnswer { answer, outcome: AskOutcome::Error(ApiError::new(ErrorCode::Unavailable, "busy")) });
    };
    let (result, ()) = tokio::join!(renew(), refuse);
    assert_eq!(result.unwrap_err(), LoginError::Renewal);
    assert_eq!(renew().await.unwrap_err(), LoginError::Timeout);
}
