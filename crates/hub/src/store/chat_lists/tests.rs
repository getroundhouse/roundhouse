use std::fmt::Debug;
use std::sync::Arc;
use std::time::Instant;

use protocol::client::chat_controls::ChatControlState;
use protocol::client::chat_lists::{Work, WorkspaceActivity, WorkspaceChange, WorkspaceRow};
use protocol::client::chat_references::Reference;
use protocol::client::related_records::Snapshot;
use protocol::event::{TaskKind, TurnOutcome};
use protocol::model::{ChatId, DraftToKeep, Rev, StartedBy};
use protocol::worker::executions::{Foreground, WorkerEvent};
use tokio::sync::watch;

use crate::store::tests::{
    another_workspace, ask_question, control_state, new_chat, open_in, store_with_chat, turn_ended, with_scan,
};
use crate::store::{Creation, FromWorker, Scan, Schedule, Store, StoreError, View, WorkspaceFact, lock};

impl Store {
    /// Watches every view of the chat. After a change, the result says which read again, and fails if any other is out
    /// of date. Only the revision that dates a whole reading can move unseen.
    pub(in crate::store) fn watches(&self, chat: &str) -> impl FnOnce() -> Vec<&'static str> {
        let id = || ChatId::from(chat);
        let workspace = self.chat(&id()).unwrap().workspace_id;
        let tabs = self.watch(View::Chats(workspace.clone()));
        let index = self.watch_index();
        let on = |view| self.watch(view);
        let checks = [
            self.agrees("needs", on(View::Needs), id(), |s, scan, _| Ok(s.chat_needs(scan)?.chats)),
            self.agrees("voice", on(View::Conversations), id(), |s, scan, _| s.active_conversations(scan)),
            self.agrees("controls", on(View::Controls(id())), id(), |s, _, id| {
                Ok(ChatControlState { rev: Rev::default(), ..control_state(s, id) })
            }),
            self.agrees("link", on(View::Reference(id())), id(), Self::chat_reference),
            self.agrees("meta", on(View::Meta(id())), id(), Self::chat_meta),
            self.agrees("queue", on(View::Queue(id())), id(), |s, scan, id| s.prompt_queue(scan, id, None)),
            self.agrees("background", on(View::Background(id())), id(), Self::background),
            self.agrees("composer", on(View::Composer(id())), id(), |s, scan, id| {
                Ok(s.composer_draft(scan, id)?.draft)
            }),
            self.agrees("decision", on(View::Decision(id())), id(), |s, scan, id| {
                s.decision_for(scan, id, &"ask".into()).map(|kept| (kept.open, kept.draft))
            }),
            self.agrees("related", on(View::Related(id())), id(), |s, _, id| {
                Ok(Snapshot { rev: Rev::default(), ..s.list_related_records(id)? })
            }),
            self.agrees("detail", on(View::Detail(workspace)), id(), |s, _, id| {
                s.workspace_detail(&s.chat(id)?.workspace_id)
            }),
            self.agrees("tabs", tabs, id(), |s, scan, id| s.chat_list(scan, s.chat(id)?.workspace_id, |_| None)),
            self.agrees("sidebar", index.waiting(), id(), |s, scan, _| {
                let rows = s.workspace_rows(scan, None, |_, _| None)?.into_values();
                Ok(rows.map(|row| WorkspaceRow { rev: Rev::default(), ..row }).collect::<Vec<_>>())
            }),
        ];
        move || {
            let _watched = index;
            checks.into_iter().filter_map(|woken| woken()).collect()
        }
    }

    fn agrees<T: PartialEq + Debug + 'static>(
        &self,
        view: &'static str,
        wakes: watch::Receiver<()>,
        id: ChatId,
        read: fn(&Self, &Scan, &ChatId) -> Result<T, StoreError>,
    ) -> Box<dyn FnOnce() -> Option<&'static str> + '_> {
        let shown = with_scan(|scan| read(self, scan, &id)).unwrap();
        Box::new(move || {
            if wakes.has_changed().unwrap() {
                return Some(view);
            }
            assert_eq!(with_scan(|scan| read(self, scan, &id)).unwrap(), shown, "{view} is out of date");
            None
        })
    }
}

#[test]
fn an_archive_takes_its_chats_out_of_every_view_including_the_callers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    another_workspace(&store, "elsewhere");
    let caller = protocol::model::ChatId::from("s");
    let mut target = new_chat("target", "elsewhere");
    target.by = StartedBy::Chat { chat_id: caller.clone(), call: Some("call".into()) };
    store.create_chat(&target, Creation::Seed).unwrap();
    let id = target.workspace;
    lock(&store.writer).execute("UPDATE workspaces SET status='archived' WHERE id=?", [id.as_str()]).unwrap();
    let before = store.get_workspace(&id).unwrap();
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let index = store.watch_index();
    let (initial, mut changes) = index.snapshot(&store, &scan, |_, _| None, |_| {}).unwrap();
    let mut archived = WorkspaceRow::from(&before);
    archived.activity.has_chats = true;
    assert_eq!(initial.get(&id), Some(&archived));
    let readers = [
        store.watch(View::Controls(target.id.clone())),
        store.watch(View::Meta(target.id.clone())),
        store.watch(View::Background(target.id.clone())),
        store.watch(View::Queue(target.id.clone())),
        store.watch(View::Related(caller.clone())),
        store.watch(View::Chats(id.clone())),
    ];
    store.delete_archive(&id, before.rev).unwrap();
    for watch in readers {
        assert!(watch.has_changed().unwrap());
    }
    assert!(store.list_related_records(&caller).unwrap().starts.is_empty());
    index.refresh_changed(&store, &scan, |_, _| None, |_| {}).unwrap();
    assert_eq!(changes.try_recv().unwrap(), WorkspaceChange::Remove(id));
}

#[test]
fn a_read_mark_changes_metadata_and_the_picker_without_refreshing_controls_or_work() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ask_question(&store, "first").chat_id;
    let woken = store.watches("s");
    store.append(&id, None, &protocol::fixtures::events::text("m", "Looking")).unwrap();
    assert!(woken().is_empty(), "only the transcript shows it");
    let woken = store.watches("s");
    assert!(store.mark_read(&id, store.end_of_log(&id).unwrap()).unwrap());
    assert_eq!(woken(), ["needs", "meta", "tabs", "sidebar"]);
}

#[test]
fn the_initial_scan_leaves_the_reader_free_and_a_new_draft_changes_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    another_workspace(&store, "elsewhere");
    store.create_chat(&new_chat("other", "elsewhere"), Creation::Seed).unwrap();
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let index = store.watch_index();
    let (initial, mut changes) = index
        .snapshot(
            &store,
            &scan,
            |_, _| {
                assert!(store.reader.try_lock().is_some());
                None
            },
            |_| {},
        )
        .unwrap();
    assert_eq!(initial.workspaces.len(), 2);
    let id = "s".into();
    let mut waiting = index.waiting();
    store.set_draft(&id, &DraftToKeep::new("draft"), None).unwrap();
    assert!(waiting.has_changed().unwrap());
    waiting.borrow_and_update();
    index
        .refresh_changed(
            &store,
            &scan,
            |_, chat| {
                assert_eq!(chat, &id);
                None
            },
            |_| {},
        )
        .unwrap();
    let WorkspaceChange::Activity { activity, .. } = changes.try_recv().unwrap() else { panic!() };
    assert!(activity.drafted);
}

#[test]
fn a_batch_refresh_keeps_observations_and_reads_only_chats_in_changed_workspaces() {
    use protocol::model::{LineCounts, Observed, Title};

    use crate::store::TitleTarget;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    for workspace in ["a", "z"] {
        another_workspace(&store, workspace);
        store.create_chat(&new_chat(workspace, workspace), Creation::Seed).unwrap();
    }
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let index = store.watch_index();
    let (before, mut updates) = index.snapshot(&store, &scan, |_, _| None, |_| {}).unwrap();
    let lines = Observed::Current { value: LineCounts { added: 4, removed: 3 } };
    let observe = |row: &mut WorkspaceRow| row.lines = lines.clone();
    let id = protocol::model::WorkspaceId::from("a");
    let picker = store.watch(View::Chats(id.clone()));
    store.workspace_changed(&id, &[WorkspaceFact::Lines]);
    assert!(!picker.has_changed().unwrap());
    index.refresh_changed(&store, &scan, |_, _| panic!("read a chat for a line count"), observe).unwrap();
    let WorkspaceChange::Put(row) = updates.try_recv().unwrap() else { panic!() };
    assert_eq!(row.lines, lines);
    assert_eq!(row.rev, before.get(&id).unwrap().rev);

    let title = Title::typed("New title").unwrap();
    store.rename_title(*deadline, &TitleTarget::Workspace(id.clone()), &title, || Ok(())).unwrap().unwrap();
    store.workspace_changed(&"z".into(), &[WorkspaceFact::Row]);
    store.set_draft(&"z".into(), &DraftToKeep::new("draft"), None).unwrap();
    let reads = std::cell::Cell::new(0);
    let (after, _) = index
        .snapshot(
            &store,
            &scan,
            |workspace, _| {
                assert_eq!(workspace.as_str(), "z");
                reads.set(reads.get() + 1);
                None
            },
            observe,
        )
        .unwrap();
    assert_eq!(reads.get(), 1);
    assert_eq!(after.get(&id).unwrap().activity, before.get(&id).unwrap().activity);
    assert_eq!(after.get(&id).unwrap().lines, lines);
    assert_eq!(after.get(&id).unwrap().label(), title.as_str());
    assert_eq!(after.get(&id).unwrap().rev, store.get_workspace(&id).unwrap().rev);
    assert!(after.get(&"z".into()).unwrap().activity.drafted);
    let unchanged = "w".into();
    assert!(Arc::ptr_eq(before.shared(&unchanged).unwrap(), after.shared(&unchanged).unwrap()));
    let mut local = before;
    rrpc::Apply::apply(&mut local, WorkspaceChange::Put(row), 1).unwrap();
    for through in 2..=3 {
        rrpc::Apply::apply(&mut local, updates.try_recv().unwrap(), through).unwrap();
    }
    assert_eq!(local, after);
}

#[test]
fn the_menu_counts_work_in_closed_chats_and_the_sidebar_only_marks_open_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    for name in ["wait", "closed", "failed"] {
        store.create_chat(&new_chat(name, "w"), Creation::Seed).unwrap();
    }
    let hear = |id: &str, event| {
        let woken = store.watches(id);
        store.hears(id, event);
        woken();
    };
    let set = |id: &str, kind| {
        let mut run = hub_scheduling::testing::idle();
        run.tasks.push(protocol::event::AgentTask::new(id.to_owned(), kind));
        hear(id, WorkerEvent::ExecutionChanged(Box::new(run)));
    };
    hear("s", turn_ended(TurnOutcome::Success));
    hear("failed", turn_ended(TurnOutcome::Error));
    hear("closed", turn_ended(TurnOutcome::Success));
    set("wait", TaskKind::Wait);
    set("closed", TaskKind::Command);
    store.closes("closed", true);
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let activity = || store.workspace_rows(&scan, None, |_, _| None).unwrap().into_values().next().unwrap().activity;
    let first = WorkspaceActivity {
        running: 1,
        unread: 2,
        background: 1,
        stopped_short: 1,
        has_chats: true,
        ..WorkspaceActivity::default()
    };
    assert_eq!(activity(), first);

    set("s", TaskKind::Subagent);
    let id = "s".into();
    store.mark_read(&id, store.end_of_log(&id).unwrap()).unwrap();
    store.create_chat(&new_chat("approval", "w"), Creation::Seed).unwrap();
    let mut asking = hub_scheduling::testing::running();
    asking.foreground = Foreground::WaitingApproval { turn: 1 };
    hear("approval", WorkerEvent::ExecutionChanged(Box::new(asking)));

    assert_eq!(activity(), WorkspaceActivity { running: 3, unread: 1, working: 1, waiting_for_approval: 1, ..first });
    let list = store.chat_list(&scan, "w".into(), |_| None).unwrap();
    let chat = |id: &str| list.chats.iter().find(|c| c.id.as_str() == id).unwrap();
    assert!(chat("approval").waiting);
    assert_eq!(chat("approval").open_questions, 0);
    assert_eq!(chat("failed").work, Work::Failed);
    assert_eq!(chat("s").work, Work::Working);
    assert_eq!(chat("wait").work, Work::Background);

    let interrupted = &chat("approval").id;
    store.worker_lost(&mut Schedule::new(interrupted.clone())).unwrap();
    let Reference::Found(reference) = store.chat_reference(&scan, interrupted).unwrap() else { panic!() };
    assert_eq!(reference.work, Work::Failed);
    assert_eq!(activity().stopped_short, 2);

    let mut retry = hub_scheduling::testing::running();
    retry.foreground = Foreground::Running { turn: 2 };
    hear("failed", WorkerEvent::ExecutionChanged(Box::new(retry)));
    let next = activity();
    assert_eq!((next.working, next.stopped_short, next.waiting_for_approval), (2, 1, 0));
}

#[tokio::test]
async fn both_lists_count_cards_while_the_agent_works_and_reopen_a_dropped_answer() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::model::{QuestionReply, RunId};
    use protocol::worker::executions::PromptFailure;

    use crate::chat::Announcer;
    use crate::hub::ChatKey;
    use crate::hub::tests::hub_in;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let store = hub.store();
    let first = ask_question(store, "first");
    let id = first.chat_id;
    let key = ChatKey { workspace_id: "w".into(), chat_id: id.clone() };
    let mut announcer = Announcer::new(key, store.activity(&id).unwrap().agent);
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let index = store.watch_index();
    let (mut directory, mut changes) = index.snapshot(store, &scan, |_, _| None, |_| {}).unwrap();
    let mut picker = store.watch(View::Chats("w".into()));
    assert_eq!(directory.workspaces[0].activity.open_questions, 1);
    let mut through = 0;
    let mut check = |expected| {
        assert!(picker.has_changed().unwrap());
        picker.borrow_and_update();
        index.refresh_changed(store, &scan, |_, _| None, |_| {}).unwrap();
        through += 1;
        rrpc::Apply::apply(&mut directory, changes.try_recv().unwrap(), through).unwrap();
        let row = &directory.workspaces[0];
        let stored = store.get_workspace(&row.id).unwrap();
        assert_eq!((row.rev, row.user_active_at_ms), (stored.rev, stored.user_active_at_ms));
        let activity = &row.activity;
        assert_eq!((activity.working, activity.waiting_for_approval, activity.open_questions), (1, 0, expected));
        let list = store.chat_list(&scan, "w".into(), |_| None).unwrap();
        let chat = &list.chats[0];
        assert_eq!((chat.work, chat.waiting, chat.open_questions), (Work::Working, false, expected));
        assert!(!hub.has_scheduler(&id));
    };

    let run = RunId::new(1);
    let questions = vec![first.questions[0].clone(); 2];
    let mut chat = Schedule::new(id.clone());
    store.ask_question(&mut chat, run, "second".into(), questions).unwrap();
    announcer.committed(&hub, chat.take_committed().unwrap(), None).await;
    check(2);

    let answers = vec![QuestionAnswer { typed: Some("main".into()), picked: vec![] }];
    let reply = QuestionReply { by: None, answers };
    store.reply_to_question(&mut chat, &first.question_id, reply, "m".into(), |_, _| "main".into()).unwrap();
    announcer.committed(&hub, chat.take_committed().unwrap(), None).await;
    check(1);

    let failure = PromptFailure::Rejected("too long".into());
    let failed = store.worker_event("s", WorkerEvent::PromptFailed { prompt: "m".into(), failure });
    let _ = store.record_worker_event(&mut chat, &failed, FromWorker::default()).unwrap();
    announcer.committed(&hub, chat.take_committed().unwrap(), None).await;
    check(2);

    store.withdraw_question(&mut chat, run, first.question_id, "Found it".into()).unwrap();
    announcer.committed(&hub, chat.take_committed().unwrap(), None).await;
    check(1);
}

#[test]
fn a_card_survives_stop_and_restart_and_only_counts_in_the_workspace_while_its_chat_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ask_question(&store, "first").chat_id;
    store.hears("s", turn_ended(TurnOutcome::Success));
    assert!(store.mark_read(&id, store.end_of_log(&id).unwrap()).unwrap());
    store.stops("s");
    store.hears("s", WorkerEvent::Stopped);
    store.create_chat(&new_chat("untouched", "w"), Creation::Seed).unwrap();
    drop(store);

    let store = open_in(dir.path());
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let check = |expected| {
        let rows = store.workspace_rows(&scan, None, |_, _| None).unwrap();
        let summary = &rows[&"w".into()].activity;
        assert_eq!(
            *summary,
            WorkspaceActivity { open_questions: expected, has_chats: true, ..WorkspaceActivity::default() }
        );
        let list = store.chat_list(&scan, "w".into(), |_| None).unwrap();
        let [chat, untouched] = list.chats.as_slice() else { panic!() };
        assert_eq!(chat.id, id);
        assert_eq!(untouched.open_questions, 0);
        assert_eq!((chat.work, chat.waiting, chat.open_questions), (Work::Idle, false, 1));
    };
    check(1);
    store.closes("s", true);
    check(0);
    store.closes("s", false);
    check(1);
}
