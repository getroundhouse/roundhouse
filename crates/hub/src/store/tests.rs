use protocol::capability::settings::Settings;
use protocol::event::{EventBody, NoticeLevel};
use protocol::fixtures::approval_request;
use protocol::model::{
    Account, ApprovalId, ChatId, ChatQuestion, ClientRequestId, DiffComment, DraftToKeep, ModelName, OpenQuestion, Rev,
    RunId, SetupStatus, Title, Workspace,
};

pub(crate) use super::follows::scripted::turn_ended;
use super::*;
use crate::lifecycle::Input;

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

pub(crate) fn new_chat(id: &str, workspace: &str) -> NewChat {
    let selection = hub_scheduling::testing::run().selection;
    NewChat {
        initial_title: None,
        id: id.into(),
        workspace: workspace.into(),
        by: protocol::model::StartedBy::Person,
        conversation: Some(id.into()),
        composer: protocol::prompt::ComposerSelection { selection, origin: protocol::prompt::SelectionOrigin::Unknown },
        mode: protocol::fixtures::full_access(),
    }
}

/// A repository with one workspace, `w`, and an empty chat in it, `s`.
pub(crate) fn store_with_chat(dir: &Path) -> Store {
    let store = open_in(dir);
    let now = now_ms();
    store.add_project(&"r".into(), &"repo-r".into(), "repo", "/repo", now).unwrap();
    store.insert_workspace(&workspace_w(now), &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    store.create_chat(&new_chat("s", "w"), Creation::Seed).unwrap().unwrap();
    store
}

/// Adds the workspace `id` of the repository `r` that [`store_with_chat`] adds, for a test of what's kept of another
/// workspace, which the hub keeps only of one the database has.
pub(crate) fn another_workspace(store: &Store, id: &str) {
    let placement = WorkspacePlacement::local_checkout("/repo");
    store.insert_workspace(&protocol::fixtures::workspace(id), &placement, None).unwrap();
}

pub(crate) fn sent_at(store: &Store, id: &ChatId) -> Option<i64> {
    lock(&store.reader)
        .query_row("SELECT user_active_at_ms FROM chats WHERE id = ?", [id.as_str()], OneValue::read)
        .unwrap()
}

pub(crate) fn with_scan<T>(read: impl FnOnce(&Scan) -> T) -> T {
    let until = std::sync::Arc::new(std::time::Instant::now() + waiting::LIMIT);
    read(&Scan::new(&until))
}

pub(crate) fn chat_meta(store: &Store, id: &ChatId) -> protocol::client::chats::ChatMeta {
    with_scan(|scan| store.chat_meta(scan, id)).unwrap()
}

pub(crate) fn control_state(store: &Store, id: &ChatId) -> protocol::client::chat_controls::ChatControlState {
    use hub_scheduling::testing::{claude, codex};
    use hub_scheduling::{Agents, InMemory, Stream};
    let agents = Agents::new([claude(), codex()].into());
    with_scan(|scan| store.control_state(scan, id, &InMemory::default(), &agents, Stream::Disconnected))
        .unwrap()
        .unwrap()
}

/// Sends `s` a prompt. Returns when, with the account's record if that's when it was last used.
pub(crate) fn person_sends(store: &Store) -> (i64, Option<Account>) {
    let mut chat = Schedule::new("s".into());
    let submission = hub_scheduling::testing::submission("go", hub_scheduling::Timing::Now);
    store.submit_prompt(&mut chat, &submission).unwrap();
    let sent = sent_at(store, &"s".into()).unwrap();
    (sent, chat.take_committed().and_then(|committed| committed.account))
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
    store.meets_its_worker("s");
    let asked = super::follows::scripted::plays("s", |schedule| {
        store.ask_question(schedule, RunId::new(1), key.into(), questions)
    });
    let Some(QuestionChange::Opened(open)) = asked.events.into_iter().find_map(|event| event.question) else {
        panic!("no question")
    };
    *open
}

#[test]
fn sequence_numbers_start_at_one_with_no_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    for expected in 1..=5 {
        assert_eq!(store.append(&"s".into(), None, &notice("x")).unwrap().event.seq, Seq::new(expected));
    }
    let events = store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
    assert_eq!(events.iter().map(|e| e.seq.get()).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
    assert_eq!(store.end_of_log(&"s".into()).unwrap(), Seq::new(5));
}

#[test]
fn reads_page_by_count_and_by_size_and_always_make_progress() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    for _ in 0..10 {
        store.append(&"s".into(), None, &notice(&"x".repeat(1000))).unwrap();
    }
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 3, u64::MAX, false).unwrap().len(), 3);
    assert_eq!(store.read_events(&"s".into(), Seq::new(9), 100, u64::MAX, false).unwrap().len(), 2);
    assert_eq!(store.read_events(&"s".into(), Seq::new(11), 100, u64::MAX, false).unwrap().len(), 0);
    // Stops at the size limit, but a single event larger than the limit still comes back.
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 100, 2500, false).unwrap().len(), 3);
    assert_eq!(store.read_events(&"s".into(), Seq::new(1), 100, 1, false).unwrap().len(), 1);
}

#[test]
fn open_approvals_are_those_requested_and_not_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let requested = |id: &str| EventBody::from(approval_request(id, protocol::fixtures::to_run("ls")));
    store.append(&"s".into(), None, &requested("a")).unwrap();
    store.append(&"s".into(), None, &requested("b")).unwrap();
    store.append(&"s".into(), None, &cancelled_approval("a".into())).unwrap();
    assert_eq!(store.open_approvals(&"s".into()).unwrap(), vec![ApprovalId::from("b")]);
}

/// Every record whole, as well as the log, whichever of its parts the last one changed.
#[test]
fn data_survives_reopening_and_migrations_do_not_rerun() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let s = ChatId::from("s");
    store.append(&s, None, &notice("kept")).unwrap();
    store.set_draft(&s, &DraftToKeep::new("half a thought"), None).unwrap();
    let options = Settings { model: Some(ModelName::named("haiku")), ..Settings::default() };
    store.configures(&s, &options).unwrap();
    let before = store.list_records().unwrap();
    let workspaces = store.list_workspaces(true).unwrap();
    drop(store);

    let store = open_in(dir.path());

    assert_eq!(store.read_events(&s, Seq::new(1), 10, u64::MAX, false).unwrap()[0].body, notice("kept"));
    assert_eq!(store.draft(&s).text, "half a thought");
    assert_eq!(store.chat_selection(&s).unwrap().model.as_str(), "haiku");
    assert_eq!(store.list_records().unwrap(), before);
    assert_eq!(store.list_workspaces(true).unwrap(), workspaces);
}

#[test]
fn an_event_keeps_its_run_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let first = protocol::model::RunId::new(1);
    store.append(&"s".into(), Some(first), &notice("from the agent")).unwrap();
    store.append(&"s".into(), None, &notice("from the hub")).unwrap();
    drop(store);

    let store = open_in(dir.path());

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
    let store = store_with_chat(dir.path());
    let mut seen = store.list_records().unwrap().rev;
    let mut newer = |rev: Rev, what: &str| {
        assert!(rev > seen, "{what} left revision {rev}, which isn't past {seen}");
        seen = rev;
    };
    let chat = |store: &Store| store.chat(&"s".into()).unwrap().rev;
    let workspace = |store: &Store| store.get_workspace(&"w".into()).unwrap().rev;

    store.meets_its_worker("s");
    let status_changed = chat(&store);
    newer(status_changed, "a change of status");
    store.append(&"s".into(), None, &notice("y")).unwrap();
    assert_eq!(chat(&store), status_changed, "an event alone isn't announced, so it leaves the revision");
    let model = Settings { model: Some(ModelName::named("model")), ..Settings::default() };
    store.configures(&"s".into(), &model).unwrap();
    newer(chat(&store), "a model");
    let title = Title::typed("title").unwrap();
    store.retitle_chat(&"s".into(), &title, Retitle::FirstLine).unwrap();
    newer(chat(&store), "a title");
    store.closes("s", true);
    newer(chat(&store), "closing");
    newer(store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap().rev, "a ready workspace");
    store.advance_workspace(&"w".into(), Input::StartSetup, None).unwrap().expect("it's ready");
    newer(workspace(&store), "setup");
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
    store.create_chat(&new_chat("s2", "w"), Creation::Seed).unwrap().unwrap();
    newer(store.chat(&"s2".into()).unwrap().rev, "a new chat");
    let comment = revision_comment();
    let Made::New(added) = store.add_comment(&comment, None).unwrap().made else { panic!("made before") };
    newer(added.rev, "a comment");
    newer(store.delete_comment(&"c".into()).unwrap().made.unwrap(), "removing a comment");
    newer(store.add_project(&"r2".into(), &"repo-r2".into(), "two", "/two", 0).unwrap().rev, "a project");
    newer(store.repository_in(&"r2".into(), None).unwrap().rev, "a repository");

    let records = store.list_records().unwrap();
    assert_eq!(records.rev, seen);
    let workspaces = store.list_workspaces(true).unwrap();
    assert!(workspaces.iter().all(|workspace| workspace.rev <= records.rev));
    assert!(records.projects.iter().all(|project| project.rev <= records.rev));
    assert!(records.repositories.iter().all(|repository| repository.rev <= records.rev));
    assert!(store.chats(&"w".into()).unwrap().iter().all(|chat| chat.rev <= records.rev));
    assert_eq!(store.delete_comment(&"c".into()).unwrap().made, None, "nothing to remove");
}

/// Two of the same request can both get past the hub's check before either is stored, so the store finds what the
/// first made, under the same lock as the insert.
#[test]
fn a_request_sent_again_gets_what_it_made_the_first_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());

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

    let request = ClientRequestId::from("make a chat");
    let create = |id| store.create_chat(&new_chat(id, "w"), Creation::Requested(&request)).unwrap().unwrap();
    let Made::New(first) = create("s2") else { panic!() };
    assert_eq!(create("s2"), Made::Earlier(first));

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
    let store = store_with_chat(dir.path());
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
    let store = store_with_chat(dir.path());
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
fn adding_a_repo_twice_returns_the_same_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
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
