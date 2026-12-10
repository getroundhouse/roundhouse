//! End-to-end tests for [`test_hub`]: real in-memory `Hub`, cross-platform `BytePipe`, `Wire` controls,
//! `StandInWorker` (files, patching, Ghostty terminals), and native pairing.

use std::fmt::Write as _;
use std::time::Duration;

use client_core::link::{Connect, Link, Lost, Refused};
use client_core::{Connection, Introduction, Pointer, RecordsFeed, SelectBy, SubscriptionItem};
use protocol::client::devices::{PairingStart, PairingWait};
use protocol::client::files::WorkspaceFileRead;
use protocol::model::{
    Branch, BranchName, Branches, CommitId, Head, Level, Local, Observed, OwnPullRequest, Seq, SessionStatus,
};
use protocol::terminal::TerminalSize;
use test_hub::events::{first_turn, replied, text, user_prompt};
use test_hub::{PairingWorld, TestHub, World};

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
fn seeded_world_serves_records_github_observations_and_live_events_through_real_hub() {
    let mut world = World::default();
    let repo = world.repo("aspen");
    let ws = world.workspace(&repo, "elm");
    let chat = world.chat(
        &ws,
        SessionStatus::Idle,
        first_turn(user_prompt("Hello"), [text("m1", "Hi"), replied("Hi", 2, 0.01)]),
    );
    world.workspace_mut(&ws).user_active_at_ms = Some(test_hub::NOW_MS);
    let mut last_event = world.events_from(&chat, Seq::new(1)).last().unwrap().clone();
    world.github_says.pull_requests.insert(
        ws.clone(),
        OwnPullRequest {
            pull_request: protocol::fixtures::pull_request(7),
            local: Local { uncommitted: 0, ahead: 1, behind: 0 },
        },
    );
    world.github_says.references.push(protocol::fixtures::issue("example/project", 12, "Decide"));
    let following = world.following.clone();

    let hub = TestHub::start(world);
    let client = hub.connect("test").unwrap();
    let records = RecordsFeed::start(&client);
    waiting::thread::until(WAIT, "hub records", || records.connected());

    let snap = records.snapshot();
    assert_eq!(snap.repos().len(), 1);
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
    let mut world = World::default();
    let repo = world.repo("signals");
    let ws = world.workspace(&repo, "ledger");
    world.workspace_mut(&ws).provider = "remote".into();
    world.worktree_texts.write("src/lib.rs", "fn main() {}\n");
    let (held, asked, hangs) = (world.held_list.clone(), world.asked.clone(), world.hangs_up_reading.clone());
    held.hold();

    let hub = TestHub::start(world);
    let client = hub.connect("test").unwrap();
    let records = RecordsFeed::start(&client);
    waiting::thread::until(WAIT, "hub list held", || held.held() >= 1);
    assert!(!records.connected(), "Hub list stays held until let_go");

    // Other RPCs complete while the Hub list is held.
    let contents = client.call(WorkspaceFileRead { id: ws.clone(), path: "src/lib.rs".into() }).unwrap();
    assert!(matches!(contents, protocol::model::FileContents::Text { ref text, .. } if text == "fn main() {}\n"));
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
    let mut world = World::default();
    let repo = world.repo("aspen");
    let ws = world.workspace(&repo, "elm");
    let lines = (0..100).fold(String::new(), |mut out, n| {
        let _ = writeln!(out, "line {n}\r");
        out
    });
    let term_id = world.terminal(&ws, TerminalSize { cols: 80, rows: 24 }, lines.as_bytes());
    let hub = TestHub::start(world);

    let link = Link::start(DirectConnect(hub.connector()));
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

    let worker = hub.worker(&ws).expect("stand-in worker attached");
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
fn pairing_wait_resolves_natively_through_real_hub() {
    let mut world = World::default();
    world.pairing = Some(PairingWorld { paired_device: Some("Ada’s MacBook Air") });
    let hub = TestHub::start(world);
    let client = hub.connect("test").unwrap();

    let pairing = client.call(PairingStart).unwrap();
    assert_eq!(pairing.link.hub_name, "Ada’s MacBook Pro");
    let device = client.call(PairingWait { code: pairing.code }).unwrap();
    assert_eq!(device.name, "Ada’s MacBook Air");
}

fn revised_proposal(
    workspace_id: protocol::model::WorkspaceId,
    session_id: protocol::model::SessionId,
) -> protocol::model::Proposal {
    use protocol::model::{
        Proposal, ProposalOption, ProposalQuestion, ProposalRevision, Proposed, ResponseSummary, Rev, RevisionNumber,
        RevisionSummary,
    };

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
    let first = RevisionSummary {
        number: RevisionNumber::FIRST,
        call: Some("toolu-1".into()),
        made_at_ms: 10,
        response: Some(ResponseSummary::AnotherRound { note: "Drop option B".into(), at_ms: 20 }),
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
    Proposal {
        id: "prop-1".into(),
        workspace_id,
        session_id,
        revisions: vec![first, current.summary()],
        current,
        withdrawn: None,
        created_at_ms: 10,
        rev: Rev::default(),
    }
}

#[test]
fn seeded_waits_revised_proposals_and_github_sent_survive_real_hub_reads() {
    use protocol::client::listed::Listed;
    use protocol::fixtures::observed;
    use protocol::model::{GithubSettings, Observation, ResponseSummary, SentCredential, UnusableLogin, WaitRead};

    let mut world = World::default();
    let repo = world.repo("signals");
    let ws = world.workspace(&repo, "ledger");
    let chat = world.chat(&ws, SessionStatus::Background, Vec::new());

    let mut wait = protocol::fixtures::pull_request_wait("w1");
    (wait.session_id, wait.workspace_id) = (chat.clone(), ws.clone());
    let read = WaitRead {
        pull_requests: vec![protocol::fixtures::pull_request(7)],
        observed_at_ms: 1,
        read_error: None,
        last_attempt_at_ms: 1,
        affected: Vec::new(),
    };
    world.observe(observed::wait_read(chat.clone(), wait.id.clone(), read));
    world.sessions.last_mut().unwrap().waits = vec![wait.clone()];
    world.proposals.insert(chat.clone(), vec![revised_proposal(ws.clone(), chat.clone())]);

    let blocked = SentCredential::Blocked {
        account: "github-0001".into(),
        why: UnusableLogin::Renewing,
        reason: "Renewing token".into(),
    };
    world.github_accounts.push(protocol::fixtures::github_account("github-0001"));
    world.github = Some(GithubSettings {
        account: Some("github-0001".into()),
        sent: Some(blocked.clone()),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    });

    let hub = TestHub::start(world);
    let client = hub.connect("test").unwrap();
    let feed = RecordsFeed::start(&client);
    waiting::thread::until(WAIT, "hub records", || feed.connected());
    let _ws_follow = feed.follow_workspace(&ws);

    let snap = feed.snapshot();
    assert_eq!(snap.hub_settings().and_then(|s| s.github.as_ref()).and_then(|g| g.sent.clone()), Some(blocked));
    assert_eq!(snap.session(&chat).expect("seeded session").waits.len(), 1);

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
