//! The whole harness through a client: connecting, the wire's faults, the stand-in worker's files and terminals, and
//! the stand-ins for `gh`, `ssh`, pairing and GitHub.

use std::fmt::Write as _;
use std::time::Duration;

use client_core::link::{Connect, Link, Lost, Refused};
use client_core::{Connection, Introduction, Pointer, RecordsFeed, SelectBy, SubscriptionItem};
use protocol::client::files::WorkspaceFileRead;
use protocol::model::{
    Branch, BranchName, Branches, CommitId, GhLogin, GhLoginWorks, Head, Level, Local, Observed, OwnPullRequest,
    Proposal, ProposalOption, ProposalQuestion, ProposalRevision, Proposed, Response, ResponseSummary, Rev,
    RevisionNumber, Round, Seq, SessionStatus, SshLogin,
};
use protocol::terminal::TerminalSize;
use test_hub::events::{first_turn, replied, text, user_prompt};
use test_hub::{GithubAnswer, GithubScript, TestHub};

const WAIT: Duration = Duration::from_secs(5);

struct DirectConnect<F>(F);

impl<F> Connect for DirectConnect<F>
where
    F: Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + 'static,
{
    type Failure = String;
    type With = ();

    fn connect(&mut self) -> Result<(Connection, ()), Refused<String>> {
        (self.0)(&Introduction::from("test")).map(|c| (c, ())).map_err(|e| Refused::for_a_person(e.to_string()))
    }

    fn lost(&self, lost: &Lost) -> String {
        lost.to_string()
    }
}

#[test]
fn live_hub_serves_records_github_observations_and_live_events_through_real_hub() {
    let hub = TestHub::new();
    let project = hub.project("aspen");
    let ws = hub.workspace(&project, "elm");
    let chat = hub.chat(
        &ws,
        SessionStatus::Idle,
        first_turn(user_prompt("Hello"), [text("m1", "Hi"), replied("Hi", 2, 0.01)]),
    );
    hub.update_workspace(&ws, |w| w.user_active_at_ms = Some(test_hub::NOW_MS));
    let mut last_event = hub.events_from(&chat, Seq::new(1)).into_iter().last().unwrap();
    hub.set_pull_request(
        &ws,
        Some(&OwnPullRequest {
            pull_request: protocol::fixtures::pull_request(7),
            local: Local { uncommitted: 0, ahead: 1, behind: 0 },
        }),
    );
    hub.add_reference(protocol::fixtures::issue("example/project", 12, "Decide"));
    let following = hub.following();

    let client = hub.connect("test").unwrap();
    let records = RecordsFeed::start(&client);
    waiting::thread::until(WAIT, "hub records", || records.connected());

    let snap = records.snapshot();
    assert_eq!(snap.projects().len(), 1);
    assert_eq!(snap.workspaces().len(), 1);
    assert_eq!(snap.sessions(&ws).len(), 1);
    assert_eq!(snap.workspace(&ws).unwrap().user_active_at_ms, Some(test_hub::NOW_MS));

    let _ws_follow = records.follow_workspace(&ws);
    waiting::thread::until(WAIT, "workspace pull request observation", || {
        matches!(records.snapshot().workspace_pull_request(&ws), Observed::Current { value: Some(_) })
    });

    let sub = client.follow_session(&chat, Seq::FIRST).unwrap();
    waiting::thread::until(WAIT, "session subscribed", || {
        following.any(|level| matches!(level, Level::Session { id } if id == &chat))
    });
    let added = following.send_after(&mut last_event, text("m2", "Follow-up"));
    let mut saw_added = false;
    let deadline = std::time::Instant::now() + WAIT;
    while std::time::Instant::now() < deadline {
        if let Ok(SubscriptionItem::Event(event)) = sub.items.recv_timeout(Duration::from_millis(200))
            && event.seq == added.seq
        {
            saw_added = true;
            break;
        }
    }
    assert!(saw_added, "live event reached subscribed client");
}

#[test]
fn wire_holds_hub_list_records_asked_and_hangs_up_on_file_read() {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    hub.update_workspace(&ws, |w| w.provider = "remote".into());
    hub.worker(&ws).worktree_texts().write("src/lib.rs", "fn main() {}\n");
    let (held, asked, hangs) = (hub.wire().held_list.clone(), hub.asked(), hub.wire().hangs_up_reading.clone());
    held.hold();

    let client = hub.connect("test").unwrap();
    let records = RecordsFeed::start(&client);
    waiting::thread::until(WAIT, "hub list held", || held.held() >= 1);
    assert!(!records.connected(), "Hub list stays held until let_go");

    // Other RPCs complete while the Hub list is held.
    let contents = client.call(WorkspaceFileRead { id: ws.clone(), path: "src/lib.rs".into() }).unwrap();
    assert!(
        matches!(contents.contents, protocol::model::FileContents::Text { ref text, .. } if text == "fn main() {}\n")
    );
    assert_eq!(asked.count("workspace_file_read"), 1);

    held.let_go();
    waiting::thread::until(WAIT, "hub list released", || records.connected());

    // Arm hang-up: next file read drops the connection and re-arms held_list.
    hangs.arm();
    assert!(client.call(WorkspaceFileRead { id: ws, path: "src/lib.rs".into() }).is_err());
    waiting::thread::until(WAIT, "connection closed after hangup", || client.is_disconnected());
}

fn row_text(frame: &client_core::drawn::Frame, index: usize) -> String {
    frame.rows.get(index).map_or_default(|row| row.text())
}

#[test]
fn stand_in_worker_streams_ghostty_terminals_and_branches_through_real_hub() {
    for seven in [false, true] {
        scroll_and_copy(seven);
    }
}

fn scroll_and_copy(seven: bool) {
    let hub = TestHub::new();
    let project = hub.project("aspen");
    let ws = hub.workspace(&project, "elm");
    let lines = (0..100).fold(String::new(), |mut out, n| {
        let _ = writeln!(out, "line {n}\r");
        out
    });
    let term_id = hub.terminal(&ws, TerminalSize { cols: 80, rows: 24 }, lines.as_bytes());

    let (control, application) = (hub.connector(), hub.connector_with_seven());
    let link =
        Link::start(DirectConnect(move |intro: &Introduction| if seven { application(intro) } else { control(intro) }));
    waiting::thread::until(WAIT, "link caught up", || link.hub().caught_up());
    let open = link.hub().open_terminal(&term_id);
    let mut latest = None;
    waiting::thread::until(WAIT, "initial terminal screen", || {
        if let Some(frame) = open.take_frame() {
            latest = Some(frame);
        }
        latest.as_ref().is_some_and(|f| row_text(f, 0).trim() == "line 77")
    });

    open.wheel(-60);
    waiting::thread::until(WAIT, "scrolled back history", || {
        if let Some(frame) = open.take_frame() {
            latest = Some(frame);
        }
        latest.as_ref().is_some_and(|f| row_text(f, 0).trim() == "line 17")
    });
    open.press(Pointer { col: 0.1, row: 1.5 }, SelectBy::Cells);
    open.drag(Pointer { col: 6.9, row: 2.5 });
    open.release();
    assert_eq!(open.selected_text().recv_timeout(WAIT).as_deref(), Ok("line 18\nline 19"));
    // A copy asked at once after a double click, before the word's ends have come, waits for them.
    open.press(Pointer { col: 1.5, row: 3.5 }, SelectBy::Words);
    open.release();
    assert_eq!(open.selected_text().recv_timeout(WAIT).as_deref(), Ok("line"));

    for method in ["terminal_rows", "terminal_bounds", "terminal_text"] {
        assert_eq!(hub.asked().count(method) == 0, seven, "{method} on the control pipe");
    }

    let worker = hub.connected_worker(&ws);
    let records = link.hub().records().expect("link has records feed");
    let _ws_follow = records.follow_workspace(&ws);
    let branches = Branches {
        head: Head::Branch { name: BranchName::from("feat") },
        had: vec![Branch { name: BranchName::from("feat"), tip: CommitId::from("abc"), upstream: None }],
    };
    assert!(worker.emit_branches(branches));
    waiting::thread::until(WAIT, "live branch observation", || {
        let snap = records.snapshot();
        snap.workspace(&ws)
            .and_then(|workspace| snap.workspace_branches(workspace))
            .is_some_and(|b| b.checked_out().map(|c| c.name.as_str()) == Some("feat"))
    });
}

#[test]
fn pairing_and_live_host_seams_run_natively_through_real_hub() {
    let hub = TestHub::builder()
        .github_script(GithubScript {
            users: vec![("gh-ada", GithubAnswer::user(1, "ada", None))],
            ..GithubScript::default()
        })
        .build();
    hub.pairing().allow();
    hub.gh().logged_in("ada", "gh-ada");
    hub.ssh().set(SshLogin::Key { username: "ada".into() });
    let client = hub.connector_with_seven()(&"test".into()).unwrap();

    let pairing = client.pairing_start().unwrap();
    assert_eq!(pairing.link.hub_name, "Ada’s MacBook Pro");
    test_hub::block_on(hub.hub().pair_device(&pairing.link.code, "Ada’s MacBook Air", "dev-1")).unwrap();
    let device = test_hub::block_on(client.pairing_wait(&pairing)).unwrap();
    assert_eq!(device.name, "Ada’s MacBook Air");

    let app = client_core::Hub::caught_up_on(&client);
    let gh = app.gh_login().wait().unwrap();
    assert_eq!(gh, GhLogin::LoggedIn { username: "ada".into(), works: GhLoginWorks::Yes });
    hub.gh().set_as_agents(Ok(test_hub::GhRead::LoggedOut));
    let machine = app.machine_logins().wait().unwrap();
    assert_eq!(machine.gh, Some(GhLogin::LoggedOut));
    assert_eq!(machine.ssh, SshLogin::Key { username: "ada".into() });
    hub.gh().set_as_agents(Err("gh timed out".into()));
    let partial = app.machine_logins().wait().unwrap();
    assert_eq!(partial.gh, None);
    assert_eq!(partial.ssh, machine.ssh);
    assert_eq!(app.gh_login().wait().unwrap(), gh);
}

fn revised_proposal(
    workspace_id: protocol::model::WorkspaceId,
    session_id: protocol::model::SessionId,
) -> (Proposal, Vec<ProposalRevision>) {
    let proposed = Proposed {
        title: "Holding a train".into(),
        context: String::new(),
        questions: vec![ProposalQuestion {
            header: "Where".into(),
            text: "Where should it wait?".into(),
            details: String::new(),
            options: vec![ProposalOption {
                label: "In memory".into(),
                description: String::new(),
                body: String::new(),
                letter: None,
            }],
            recommended: None,
        }],
    };
    let first = ProposalRevision {
        number: RevisionNumber::FIRST,
        changed: String::new(),
        call: Some("toolu-1".into()),
        proposed: proposed.clone(),
        made_at_ms: 10,
        response: Some(Response::AnotherRound(Round { note: "Drop option B".into(), at_ms: 20 })),
        images: Vec::new(),
    };
    let current = ProposalRevision {
        number: RevisionNumber(2),
        changed: "Dropped B".into(),
        call: Some("toolu-2".into()),
        proposed,
        made_at_ms: 30,
        response: None,
        images: Vec::new(),
    };
    let proposal = Proposal {
        id: "prop-1".into(),
        workspace_id,
        session_id,
        revisions: vec![first.summary(), current.summary()],
        current: current.clone(),
        withdrawn: None,
        created_at_ms: 10,
        rev: Rev::default(),
    };
    (proposal, vec![first, current])
}

#[test]
fn seeded_waits_revised_proposals_and_github_sent_survive_real_hub_reads() {
    use protocol::client::listed::Listed;
    use protocol::fixtures::observed;
    use protocol::model::{GithubSettings, Observation, SentCredential, UnusableLogin, WaitRead};

    let hub = TestHub::new();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, SessionStatus::Background, Vec::new());

    let mut wait = protocol::fixtures::pull_request_wait("w1");
    (wait.session_id, wait.workspace_id) = (chat.clone(), ws.clone());
    let read = WaitRead {
        pull_requests: vec![protocol::fixtures::pull_request(7)],
        observed_at_ms: 1,
        read_error: None,
        last_attempt_at_ms: 1,
        affected: Vec::new(),
    };
    hub.add_wait(&wait);
    hub.observe(observed::wait_read(chat.clone(), wait.id.clone(), read));
    let (proposal, revisions) = revised_proposal(ws.clone(), chat.clone());
    hub.add_proposal_revisions(&proposal, &revisions);

    let blocked = SentCredential::Blocked {
        account: "github-0001".into(),
        why: UnusableLogin::Renewing,
        reason: "Renewing token".into(),
    };
    hub.github().add_account(&protocol::fixtures::github_account("github-0001"));
    // Seeded, since the hub won't make an account whose login is being renewed the default.
    hub.github().set_settings(&GithubSettings {
        account: Some("github-0001".into()),
        sent: Some(blocked.clone()),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    });

    let client = hub.connect("test").unwrap();
    let feed = RecordsFeed::start(&client);
    waiting::thread::until(WAIT, "hub records", || feed.connected());

    let snap = feed.snapshot();
    assert_eq!(snap.hub_settings().and_then(|s| s.github.as_ref()).and_then(|g| g.sent.clone()), Some(blocked));
    assert_eq!(snap.session(&chat).expect("seeded session").follows.len(), 1);

    let session_sub = client.follow_session(&chat, Seq::default()).unwrap();
    let SubscriptionItem::Listed(listed) = session_sub.items.recv_timeout(WAIT).unwrap() else {
        panic!("expected Listed");
    };
    let Listed::Session(listed) = *listed else { panic!("expected Listed::Session") };
    assert_eq!(listed.proposals[0].revisions.len(), 2);
    assert_eq!(listed.proposals[0].revisions[0].call.as_ref().map(protocol::model::ToolUseId::as_str), Some("toolu-1"));
    assert!(matches!(listed.proposals[0].revisions[0].response, Some(ResponseSummary::AnotherRound { .. })));
    let has_wait_read = listed.observations.iter().any(|obs| {
        matches!(
            obs,
            Observation::WaitRead {
                wait: id,
                read: Observed::Current { value } | Observed::AsOf { value, .. },
                ..
            } if id == &wait.id && value.read_error.is_none() && value.pull_requests.len() == 1
        )
    });
    assert!(has_wait_read, "expected seeded WaitRead observation");
}

#[test]
fn a_worktree_s_file_reads_as_ignored_only_where_a_test_says_git_ignores_it() {
    let hub = TestHub::new();
    let ws = hub.workspace(&hub.project("signals"), "ledger");
    hub.update_all_files(|files| {
        files.worktree_texts.write("src/lib.rs", "fn main() {}\n");
        files.worktree_texts.write(".context/notes.md", "kept out\n");
        files.ignored_files.insert(".context/notes.md".into());
    });
    let client = hub.connect("test").unwrap();
    let ignored = |path: &str| client.call(WorkspaceFileRead { id: ws.clone(), path: path.into() }).unwrap().ignored;

    assert!(ignored(".context/notes.md"));
    assert!(!ignored("src/lib.rs"));
}

#[test]
fn a_lost_gh_reply_leaves_the_account_and_default_in_the_feed_without_replaying() {
    let hub = TestHub::builder()
        .github_script(GithubScript {
            users: vec![("ada-token", GithubAnswer::user(7, "ada", None))],
            ..GithubScript::default()
        })
        .build();
    hub.gh().logged_in("ada", "ada-token");
    let connect = hub.connector_with_seven();
    let app = client_core::Hub::caught_up_on(&connect(&"desktop".into()).unwrap());
    let feed = app.records().unwrap();
    waiting::thread::until(WAIT, "initial records", || feed.connected());
    let method = "GithubLogins.connect_gh";
    hub.wire().lose_next_seven_reply(method);
    assert!(matches!(app.connect_gh().wait(), Err(client_core::ClientError::Disconnected)));
    let connected = || {
        let records = feed.snapshot();
        let accounts = records.github_accounts();
        let [account] = accounts.as_slice() else { return false };
        account.held_login.is_some_and(|held| held.how == protocol::model::GithubLoginKind::Gh)
            && records.github_username(account).to_string() == "ada"
            && records.hub_settings().and_then(|s| s.github.as_ref()).and_then(|g| g.account.as_ref())
                == Some(&account.id)
    };
    waiting::thread::until(WAIT, "connected account and default", connected);
    app.carry_on_to(&connect(&"desktop".into()).unwrap());
    waiting::thread::until(WAIT, "reconnected", || feed.connected() && connected());
    assert_eq!(hub.asked().count(method), 1);
}
