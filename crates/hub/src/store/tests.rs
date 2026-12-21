use protocol::capability::settings::Settings;
use protocol::event::{EventBody, NoticeLevel};
use protocol::fixtures::approval_request;
use protocol::model::{
    ApprovalId, ChatQuestion, ClientRequestId, DiffComment, DraftToKeep, ModelName, OpenQuestion, Rev, SessionId,
    SessionStatus, SetupStatus, Title, Workspace,
};

use super::*;

pub(crate) fn hold_reader(store: &Store) -> parking_lot::MutexGuard<'_, rusqlite::Connection> {
    store.reader.lock()
}

pub(crate) fn project_summaries(store: &Store) -> protocol::client::projects::ProjectList {
    let until = std::sync::Arc::new(std::time::Instant::now() + protocol::client_to_hub::INITIAL_READ);
    store.project_summaries(&Scan::new(&until)).unwrap()
}

/// Opens a store in `dir`, with its backups beside it. One that isn't there yet starts as a copy of one already
/// migrated.
pub(crate) fn open_in(dir: &Path) -> Store {
    let path = dir.join("hub.db");
    migrated::copy_to(&path);
    Store::open(&path, &dir.join("backups")).unwrap()
}

/// A repository with one workspace, `w`, and one idle session in it, `s`.
pub(crate) fn store_with_session(dir: &Path) -> Store {
    let store = open_in(dir);
    let now = now_ms();
    store.add_project(&"r".into(), &"repo-r".into(), "repo", "/repo", now).unwrap();
    store.insert_workspace(&workspace_w(now), &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    store.insert_session(&idle_session(now), None).unwrap();
    store
}

/// Adds the workspace `id` of the repository `r` that [`store_with_session`] adds, for a test of what's kept of another
/// workspace, which the hub keeps only of one the database has.
pub(crate) fn another_workspace(store: &Store, id: &str) {
    let placement = WorkspacePlacement::local_checkout("/repo");
    store.insert_workspace(&protocol::fixtures::workspace(id), &placement, None).unwrap();
}

pub(crate) fn idle_session(now: i64) -> StoredSession {
    StoredSession {
        session: Session {
            created_at_ms: now,
            updated_at_ms: now,
            open_approvals: Vec::new(),
            untaken: Some(Vec::new()),
            agent_opened: Some(false),
            ..protocol::fixtures::session("s")
        },
        agent_session_id: Some("s".into()),
    }
}

/// Ready in the repository `r`, before its setup has started.
pub(crate) fn workspace_w(now: i64) -> Workspace {
    Workspace {
        name: "alder".into(),
        branch: "alder".into(),
        created_at_ms: now,
        setup: SetupStatus::NotStarted,
        ..protocol::fixtures::workspace("w")
    }
}

pub(super) fn notice(text: &str) -> EventBody {
    EventBody::Notice { level: NoticeLevel::Info, message: text.into(), subagent: None }
}

pub(super) fn ask_question(store: &Store, key: &str) -> OpenQuestion {
    let question = protocol::fixtures::question("Where?", &[], false);
    let questions = vec![ChatQuestion { question, context: Some("Pick a branch.".into()) }];
    let body = EventBody::QuestionAsked { question_id: key.into(), questions, reply: None, withdrawn: None };
    let saved = store.append(&"s".into(), None, &body, None, None, None).unwrap();
    let Some(QuestionChange::Opened(open)) = saved.question else { panic!("no question") };
    *open
}

#[test]
fn sequence_numbers_start_at_one_with_no_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    for expected in 1..=5 {
        assert_eq!(
            store.append(&"s".into(), None, &notice("x"), None, None, None).unwrap().event.seq,
            Seq::new(expected)
        );
    }
    let events = store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    assert_eq!(events.iter().map(|e| e.seq.get()).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
    assert_eq!(store.get_session(&"s".into()).unwrap().session.last_seq, Seq::new(5));
}

#[test]
fn a_status_change_commits_with_its_event() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.append(&"s".into(), None, &notice("x"), None, None, Some(SessionStatus::Running.into())).unwrap();
    assert_eq!(store.get_session(&"s".into()).unwrap().session.status, SessionStatus::Running);
    store.append(&"s".into(), None, &notice("x"), None, None, None).unwrap();
    assert_eq!(store.get_session(&"s".into()).unwrap().session.status, SessionStatus::Running);
}

#[test]
fn a_repeated_client_msg_id_returns_the_original_and_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = store.append(&"s".into(), None, &notice("a"), None, Some(&"msg-1".into()), None).unwrap();
    assert!(!first.duplicate);
    store.append(&"s".into(), None, &notice("b"), None, None, None).unwrap();
    let again = store.append(&"s".into(), None, &notice("c"), None, Some(&"msg-1".into()), None).unwrap();
    assert!(again.duplicate);
    assert_eq!(again.event, first.event, "the same event, in the same place");
    assert_eq!(store.get_session(&"s".into()).unwrap().session.last_seq, Seq::new(2));
}

#[test]
fn reads_page_by_count_and_by_size_and_always_make_progress() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    for _ in 0..10 {
        store.append(&"s".into(), None, &notice(&"x".repeat(1000)), None, None, None).unwrap();
    }
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 3, u64::MAX, false).unwrap().len(), 3);
    assert_eq!(store.read_events(&"s".into(), Seq::new(9), 100, u64::MAX, false).unwrap().len(), 2);
    assert_eq!(store.read_events(&"s".into(), Seq::new(11), 100, u64::MAX, false).unwrap().len(), 0);
    // Stops at the size limit, but a single event larger than the limit still comes back.
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 100, 2500, false).unwrap().len(), 3);
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 100, 1, false).unwrap().len(), 1);
}

#[test]
fn raw_lines_are_kept_and_only_returned_when_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.append(&"s".into(), None, &notice("x"), Some("{\"original\":true}"), None, None).unwrap();
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 1, u64::MAX, false).unwrap()[0].raw, None);
    assert_eq!(
        store.read_events(&"s".into(), Seq::new(1), 1, u64::MAX, true).unwrap()[0].raw.as_deref(),
        Some("{\"original\":true}")
    );
}

#[test]
fn open_approvals_are_those_requested_and_not_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let requested = |id: &str| EventBody::from(approval_request(id, protocol::fixtures::to_run("ls")));
    store.append(&"s".into(), None, &requested("a"), None, None, None).unwrap();
    store.append(&"s".into(), None, &requested("b"), None, None, None).unwrap();
    store.append(&"s".into(), None, &cancelled_approval("a".into()), None, None, None).unwrap();
    assert_eq!(store.open_approvals(&"s".into()).unwrap(), vec![ApprovalId::from("b")]);
}

/// Every record whole, as well as the log, whichever of its parts the last one changed.
#[test]
fn data_survives_reopening_and_migrations_do_not_rerun() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let s = SessionId::from("s");
    store.append(&s, None, &notice("kept"), None, None, None).unwrap();
    store.set_draft(&s, &DraftToKeep::new("half a thought"), None).unwrap();
    let options = Settings { model: Some(ModelName::named("haiku")), ..Settings::default() };
    store.set_session_settings(&s, &options, None).unwrap();
    let before = store.list_records().unwrap();
    drop(store);

    let store = open_in(dir.path());

    assert_eq!(store.read_events(&s, Seq::new(1), 10, u64::MAX, false).unwrap()[0].body, notice("kept"));
    let session = &before.sessions[0];
    assert_eq!((session.draft.text.as_str(), session.model.as_str()), ("half a thought", "haiku"), "as it was changed");
    assert_eq!(store.list_records().unwrap(), before, "every record, whole");
}

#[test]
fn an_event_keeps_its_run_and_no_run_is_handed_out_twice() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = store.next_run().unwrap();
    store.append(&"s".into(), Some(first), &notice("from the agent"), None, None, None).unwrap();
    store.append(&"s".into(), None, &notice("from the hub"), None, None, None).unwrap();
    drop(store);

    let store = open_in(dir.path());
    let second = store.next_run().unwrap();

    assert!(second > first, "a reopened store handed out {second} after {first}");
    let events = store.read_events(&"s".into(), Seq::new(1), 10, u64::MAX, false).unwrap();
    assert_eq!(events.iter().map(|e| e.run).collect::<Vec<_>>(), vec![Some(first), None]);
}

fn revision_comment() -> DiffComment {
    DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: protocol::model::DiffSide::New,
        line: 1,
        range: None,
        text: "x".into(),
        created_at_ms: 0,
        rev: Rev::default(),
    }
}

/// A list says how far it reaches too, so a client can always tell which of two copies is newer.
#[test]
fn every_change_to_a_record_gives_it_a_newer_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut seen = store.list_records().unwrap().rev;
    let mut newer = |rev: Rev, what: &str| {
        assert!(rev > seen, "{what} left revision {rev}, which isn't past {seen}");
        seen = rev;
    };
    let session = |store: &Store| store.get_session(&"s".into()).unwrap().session.rev;
    let workspace = |store: &Store| store.get_workspace(&"w".into()).unwrap().rev;

    store.append(&"s".into(), None, &notice("x"), None, None, Some(SessionStatus::Running.into())).unwrap();
    let status_changed = session(&store);
    newer(status_changed, "a change of status");
    store.append(&"s".into(), None, &notice("y"), None, None, None).unwrap();
    assert_eq!(session(&store), status_changed, "an event alone isn't announced, so it leaves the revision");
    let model = Settings { model: Some(ModelName::named("model")), ..Settings::default() };
    store.set_session_settings(&"s".into(), &model, None).unwrap();
    newer(session(&store), "a model");
    let title = Title::typed("title").unwrap();
    store.retitle_session(&"s".into(), &title, Retitle::FirstLine).unwrap();
    newer(session(&store), "a title");
    store.set_session_closed(&"s".into(), Some(1)).unwrap();
    newer(session(&store), "closing");
    newer(store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap().rev, "a ready workspace");
    newer(store.set_workspace_setup(&"w".into(), SetupStatus::Running).unwrap().rev, "setup");
    store.set_workspace_branch(&"w".into(), &"renamed".into()).unwrap();
    newer(workspace(&store), "a branch");
    newer(store.retitle_workspace(&"w".into(), &title, Retitle::FirstLine).unwrap().record.rev, "a title");
    newer(store.start_move(&"w".into(), Move::Archive).unwrap().unwrap().rev, "being archived");
    newer(store.end_move(&"w".into(), Move::Archive, Ended::Done).unwrap().0.rev, "archiving");
    let mut half_made = store.get_workspace(&"w".into()).unwrap();
    half_made.id = "w2".into();
    half_made.name = "birch".into();
    half_made.instance_id = "w2".into();
    store.insert_workspace(&half_made, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    newer(store.get_workspace(&"w2".into()).unwrap().rev, "a new workspace");
    newer(store.discard_workspace(&"w2".into(), "couldn't fetch").unwrap().0.unwrap(), "removing a workspace");
    let mut another = store.get_session(&"s".into()).unwrap();
    another.session.id = "s2".into();
    store.insert_session(&another, None).unwrap();
    newer(store.get_session(&"s2".into()).unwrap().session.rev, "a new session");
    let comment = revision_comment();
    let Made::New(added) = store.add_comment(&comment, None).unwrap().made else { panic!("made before") };
    newer(added.rev, "a comment");
    newer(store.delete_comment(&"c".into()).unwrap().made.unwrap(), "removing a comment");
    newer(store.add_project(&"r2".into(), &"repo-r2".into(), "two", "/two", 0).unwrap().rev, "a project");
    newer(store.repository_in(&"r2".into(), None).unwrap().rev, "a repository");

    let records = store.list_records().unwrap();
    assert_eq!(records.rev, seen);
    let revs = records
        .projects
        .iter()
        .map(|r| r.rev)
        .chain(records.repositories.iter().map(|r| r.rev))
        .chain(records.workspaces.iter().map(|w| w.rev));
    assert!(revs.chain(records.sessions.iter().map(|s| s.rev)).all(|rev| rev <= records.rev));
    assert_eq!(store.delete_comment(&"c".into()).unwrap().made, None, "nothing to remove");
}

/// Two of the same request can both get past the hub's check before either is stored, so the store finds what the
/// first made, under the same lock as the insert.
#[test]
fn a_request_sent_again_gets_what_it_made_the_first_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());

    let mut workspace = store.get_workspace(&"w".into()).unwrap();
    let request = ClientRequestId::from("make a workspace");
    (workspace.id, workspace.name, workspace.instance_id) = ("w2".into(), "birch".into(), "w2".into());
    let placement = WorkspacePlacement::local_checkout("/repo");
    let Some(Made::New(first)) = store.insert_workspace(&workspace, &placement, Some(&request)).unwrap() else {
        panic!()
    };
    (workspace.id, workspace.name, workspace.instance_id) = ("w3".into(), "cedar".into(), "w3".into());
    let again = store.insert_workspace(&workspace, &placement, Some(&request)).unwrap();
    assert_eq!(again, Some(Made::Earlier(first)), "a workspace");

    let mut session = store.get_session(&"s".into()).unwrap();
    let request = ClientRequestId::from("make a session");
    session.session.id = "s2".into();
    let Made::New(first) = store.insert_session(&session, Some(&request)).unwrap() else { panic!() };
    session.session.id = "s3".into();
    let Made::Earlier(again) = store.insert_session(&session, Some(&request)).unwrap() else { panic!("a session") };
    assert_eq!(again.session, first.session);

    let mut comment = DiffComment {
        id: "c1".into(),
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: protocol::model::DiffSide::New,
        line: 1,
        range: None,
        text: "x".into(),
        created_at_ms: 0,
        rev: Rev::default(),
    };
    let request = ClientRequestId::from("add a comment");
    let Made::New(first) = store.add_comment(&comment, Some(&request)).unwrap().made else { panic!() };
    comment.id = "c2".into();
    assert_eq!(store.add_comment(&comment, Some(&request)).unwrap().made, Made::Earlier(first), "a comment");
    assert_eq!(store.list_comments(&"w".into()).unwrap().len(), 1);
}

#[test]
fn comments_belong_to_a_workspace_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let comment = DiffComment {
        id: "c1".into(),
        workspace_id: "w".into(),
        path: "src/a.rs".into(),
        side: protocol::model::DiffSide::New,
        line: 12,
        range: None,
        text: "Rename this".into(),
        created_at_ms: 1,
        rev: Rev::default(),
    };
    let Made::New(stored) = store.add_comment(&comment, None).unwrap().made else { panic!("made before") };
    assert_eq!(stored, DiffComment { rev: stored.rev, ..comment });
    assert_eq!(store.list_comments(&"w".into()).unwrap(), vec![stored]);
    assert_eq!(store.list_comments(&"other".into()).unwrap(), vec![]);
    store.delete_comment(&"c1".into()).unwrap();
    assert_eq!(store.list_comments(&"w".into()).unwrap(), vec![]);
}

#[test]
fn each_workspace_gets_its_own_ports() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    assert_eq!(store.next_port_base().unwrap(), 55_010);
    let mut next = store.get_workspace(&"w".into()).unwrap();
    next.id = "w2".into();
    next.name = "birch".into();
    next.instance_id = "w2".into();
    next.port_base = 55_010;
    store.insert_workspace(&next, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    assert_eq!(store.next_port_base().unwrap(), 55_020);
}

#[test]
fn a_setup_cut_off_by_a_restart_counts_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.set_workspace_setup(&"w".into(), SetupStatus::Running).unwrap();
    store.fail_interrupted_setups().unwrap();
    assert_eq!(store.get_workspace(&"w".into()).unwrap().setup, SetupStatus::Failed { code: None });
    store.set_workspace_setup(&"w".into(), SetupStatus::Succeeded).unwrap();
    store.fail_interrupted_setups().unwrap();
    assert_eq!(store.get_workspace(&"w".into()).unwrap().setup, SetupStatus::Succeeded);
}

#[test]
fn adding_a_repo_twice_returns_the_same_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let again = store.add_project(&"other".into(), &"repo-other".into(), "repo", "/repo", 0).unwrap();
    assert_eq!(again.id, "r".into());
}

#[test]
fn a_store_that_stops_writing_keeps_its_writer_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());

    store.stop_writing();

    assert!(store.writer_is_held());
}
