//! Whose login a launch has, and what keeps a chat from launching or moving to another account.

use hub_scheduling::testing::{another_agent, idle, submission};
use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{AccountId, AgentKind, ChatId, RunId, Seq, StoppedBy};
use protocol::worker::executions::{ControlOutcome, Execution, PromptFailure, WorkerEvent};
use protocol::worker::reads::follow_prompt;
use rrpc::{Event, SourceId};

use super::super::super::tests::{new_chat, store_with_chat};
use super::super::super::{ChatLogin, Connecting, LaunchLogin, Placed, Store};
use super::super::{FromWorker, InTheWay, Report, Schedule};
use crate::login_files::LoginFile;
use crate::scheduling::{Disposition, Ending, Failure, ScheduleControl, Timing};

/// A chat on neither of the hub's two logins, `work` and `personal`.
struct Chat {
    store: Store,
    schedule: Schedule,
    position: u64,
    _dir: tempfile::TempDir,
}

fn id() -> ChatId {
    "s".into()
}

fn chosen(on: ChatLogin, account: &str) -> LaunchLogin {
    let supplied = SuppliedLogin { source: LoginSource::HubToken, expires_at_ms: None };
    LaunchLogin { on, given: Some((account.into(), Placed::ByDefault)), supplied, no_account_to_spare: false }
}

impl Chat {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        for name in ["work", "personal"] {
            let (account, file) = (AccountId::from(name), LoginFile::new());
            let connecting = Connecting {
                account: &account,
                agent: AgentKind::Claude,
                name,
                file: &file,
                connected_at_ms: 100,
                ends_at_ms: None,
                registration: None,
            };
            store.connect_login(&connecting).unwrap();
        }
        let mut chat = Self { store, schedule: Schedule::new(id()), position: 0, _dir: dir };
        chat.runs(Execution::without_an_agent());
        chat
    }

    fn sends(&mut self, prompt: &str, timing: Timing) {
        self.store.submit_prompt(&mut self.schedule, &submission(prompt, timing)).unwrap();
    }

    fn hands_over(&mut self, prompt: &str, login: &LaunchLogin) -> Option<RunId> {
        self.store.hand_over(&mut self.schedule, &prompt.into(), Some(login)).unwrap()
    }

    fn starts_an_agent(&mut self, login: &LaunchLogin) -> RunId {
        self.store.start_run(&mut self.schedule, AgentKind::Claude, Some(login)).unwrap().unwrap()
    }

    fn moves(&mut self, account: &str) -> Result<(), InTheWay> {
        self.store.move_chat(&mut self.schedule, AgentKind::Claude, &account.into()).unwrap()
    }

    fn is_unprepared(&mut self, prompt: &str) {
        self.store.prompt_unprepared(&mut self.schedule, &prompt.into(), "no such model".into()).unwrap();
    }

    fn runs(&mut self, execution: Execution) {
        assert_eq!(self.hears(WorkerEvent::ExecutionChanged(Box::new(execution))), Report::Recorded);
    }

    fn hears(&mut self, value: WorkerEvent) -> Report {
        self.hears_while(value, FromWorker::default())
    }

    fn hears_while(&mut self, value: WorkerEvent, known: FromWorker<'_>) -> Report {
        self.position += 1;
        let event = Event {
            method: "Executions.events".to_owned(),
            source: SourceId { source: [1; 16], generation: [1; 16] },
            position: self.position,
            value,
        };
        self.store.record_worker_event(&mut self.schedule, &event, known).unwrap()
    }

    fn account(&self) -> Option<AccountId> {
        self.store.chat_account(&id()).unwrap()
    }

    fn log(&self) -> Vec<EventBody> {
        let events = self.store.read_events(&id(), Seq::FIRST, 100, u64::MAX, false).unwrap();
        events.into_iter().map(|event| event.body).collect()
    }

    fn is_unfinished(&self) -> bool {
        self.store.unfinished_chats(None).unwrap() == [id()]
    }
}

#[test]
fn a_launch_records_its_login_unless_the_chat_has_moved_since_it_was_chosen() {
    let mut chat = Chat::new();
    chat.sends("a", Timing::Now);
    chat.moves("personal").unwrap();
    let before = chat.store.saved_schedule(&id()).unwrap();

    assert_eq!(chat.hands_over("a", &chosen(ChatLogin::NoneYet, "work")), None);
    assert_eq!(chat.store.saved_schedule(&id()).unwrap(), before);
    assert_eq!(chat.account(), Some("personal".into()));

    let on = ChatLogin::Hub("personal".into());
    let run = chat.hands_over("a", &chosen(on, "personal")).unwrap();
    assert_eq!(chat.store.run_login(&id(), run).unwrap(), Some("personal".into()));
    assert_eq!(chat.store.saved_schedule(&id()).unwrap().handoff, Some("a".into()));
}

#[test]
fn a_chat_moves_once_nothing_is_running_or_starting_on_its_old_account() {
    let mut chat = Chat::new();
    chat.sends("a", Timing::Now);
    let run = chat.hands_over("a", &chosen(ChatLogin::NoneYet, "work")).unwrap();
    assert!(chat.schedule.take_committed().unwrap().forget_cache, "first placement");
    assert_eq!(chat.moves("personal"), Err(InTheWay::Launch));

    chat.runs(idle());
    assert_eq!(chat.moves("personal"), Err(InTheWay::Run(run)));
    assert_eq!(chat.moves("work"), Ok(()), "it's on that one");
    assert!(!chat.schedule.take_committed().unwrap().forget_cache);
    assert_eq!(chat.account(), Some("work".into()));

    chat.store.never_handed_over(&mut chat.schedule).unwrap();
    chat.runs(Execution::without_an_agent());
    let agent = another_agent().agent;
    let other = chat.store.move_chat(&mut chat.schedule, agent, &"personal".into()).unwrap();
    assert_eq!(other, Err(InTheWay::AgentChanged));
    assert_eq!(chat.account(), Some("work".into()));

    assert_eq!(chat.moves("personal"), Ok(()));
    assert!(chat.schedule.take_committed().unwrap().forget_cache);
    assert_eq!(chat.account(), Some("personal".into()));

    chat.store.clear_login(&"work".into()).unwrap();
    assert_eq!(chat.moves("work"), Err(InTheWay::LoginChanged));
    assert_eq!(chat.account(), Some("personal".into()));
}

/// What settles a launch, and its name.
type Way<'a> = (&'a str, &'a dyn Fn(&mut Chat, RunId));

/// The hub can lose the connection, or restart, before it hears what came of the launch.
#[test]
fn a_launch_for_no_prompt_keeps_the_chat_on_its_account_until_its_worker_accounts_for_it() {
    let completed = |run, outcome| WorkerEvent::ControlCompleted { id: "goal".into(), run, control: None, outcome };
    let outstanding = |control| WorkerEvent::Outstanding { prompt: None, stop: false, control };
    let ways: [Way<'_>; 5] = [
        ("refused", &|chat, run| {
            assert_eq!(chat.hears(completed(run, ControlOutcome::Refused("no".into()))), Report::Recorded);
        }),
        ("gone", &|chat, run| assert_eq!(chat.hears(completed(run, ControlOutcome::Gone)), Report::Recorded)),
        ("never arrived", &|chat, _| assert_eq!(chat.hears(outstanding(None)), Report::Recorded)),
        ("worker lost", &|chat, _| chat.store.worker_lost(&mut chat.schedule).unwrap()),
        ("stopped", &|chat, _| {
            chat.store.stop_chat(&mut chat.schedule, StoppedBy::Person, true).unwrap();
            assert_eq!(chat.hears(WorkerEvent::Stopped), Report::StopFinished);
        }),
    ];
    for (way, settle) in ways {
        let mut chat = Chat::new();
        let run = chat.starts_an_agent(&chosen(ChatLogin::NoneYet, "work"));
        chat.schedule = Schedule::new(id());
        assert!(chat.is_unfinished(), "{way}: startup has to open it");
        assert_eq!(chat.moves("personal"), Err(InTheWay::Launch), "{way}");

        let other = completed(RunId::new(run.get() + 1), ControlOutcome::Gone);
        assert_eq!(chat.hears(other), Report::Recorded);
        assert_eq!(chat.hears(outstanding(Some("goal".into()))), Report::Recorded);
        let sent_since = FromWorker { asking: true, ..FromWorker::default() };
        assert_eq!(chat.hears_while(outstanding(None), sent_since), Report::Recorded);
        assert_eq!(chat.moves("personal"), Err(InTheWay::Launch), "{way}: nothing has settled it");

        settle(&mut chat, run);
        assert!(!chat.is_unfinished(), "{way}");
        assert_eq!(chat.moves("personal"), Ok(()), "{way}: no agent is needed to move");
        assert_eq!(chat.account(), Some("personal".into()), "{way}");
    }
}

#[test]
fn a_prompt_that_cant_be_prepared_fails_with_why_and_one_in_the_queue_stays_there() {
    let failed = ScheduleControl::Failed { why: Failure::Launch { cause: "no such model".into() } };
    let mut chat = Chat::new();
    chat.sends("a", Timing::Now);
    chat.sends("b", Timing::Later);
    chat.is_unprepared("b");
    assert_eq!(chat.store.saved_schedule(&id()).unwrap().control, ScheduleControl::Active, "b wasn't next");

    chat.is_unprepared("a");
    let saved = chat.store.saved_schedule(&id()).unwrap();
    assert_eq!(saved.control, failed);
    assert_eq!(saved.queue.iter().map(|prompt| prompt.id.as_str()).collect::<Vec<_>>(), ["b"]);
    let how = Ending::Failed(PromptFailure::Launch("no such model".into()));
    let a = chat.store.scheduled_prompt(&id(), &"a".into()).unwrap();
    assert_eq!(a.disposition, Disposition::Ended { how });
    let log = chat.log();
    let [
        EventBody::UserPrompt { .. },
        EventBody::PromptDropped { .. },
        EventBody::AgentExited { reason, stderr_tail, .. },
    ] = &log[..]
    else {
        panic!("{log:?}")
    };
    assert_eq!((reason, &stderr_tail[..]), (&ExitReason::StartFailed, &["no such model".to_owned()][..]));

    let mut chat = Chat::new();
    chat.sends("c", Timing::Later);
    assert!(chat.is_unfinished(), "an active queue moves by itself");
    chat.is_unprepared("c");
    assert!(!chat.is_unfinished(), "a failed queue waits for a command");
    let saved = chat.store.saved_schedule(&id()).unwrap();
    assert_eq!((saved.control, &saved.queue[0].disposition), (failed, &Disposition::Queued));
}

/// The person can put the chat on an account as soon as it says that it needs one.
#[test]
fn a_prompt_that_fails_for_want_of_an_account_tells_followers_so_and_leaves_the_chat_free_to_move() {
    let mut chat = Chat::new();
    let follower = new_chat("follower", "w");
    chat.store.create_chat(&follower, crate::store::Creation::Seed).unwrap().unwrap();
    chat.store.follow_chat(&"follower".into(), &id()).unwrap();

    chat.sends("a", Timing::Now);
    assert!(chat.store.needs_an_account(&mut chat.schedule).unwrap());
    chat.is_unprepared("a");
    let [told] = chat.store.news_in("follower").try_into().unwrap();
    assert_eq!(follow_prompt(&told.from).unwrap()["failure"]["kind"], "no_account");

    assert_eq!(chat.moves("personal"), Ok(()));
    assert!(chat.schedule.take_committed().unwrap().forget_cache);
    assert!(!chat.store.needs_an_account(&mut chat.schedule).unwrap(), "it's on one");
    assert!(!chat.store.activity(&id()).unwrap().needs_account);
}

/// Startup opens these chats, and so does connecting to their worker.
#[test]
fn a_chat_is_unfinished_while_it_has_a_prompt_a_run_or_a_stop() {
    let mut chat = Chat::new();
    assert!(!chat.is_unfinished());
    chat.sends("a", Timing::Now);
    assert!(chat.is_unfinished(), "a prompt waits");
    chat.sends("b", Timing::Now);
    chat.is_unprepared("a");
    assert!(chat.is_unfinished(), "the second pending prompt still goes after a failure");
    chat.sends("later", Timing::Later);

    chat.runs(idle());
    chat.store.stop_chat(&mut chat.schedule, StoppedBy::Person, true).unwrap();
    assert!(chat.is_unfinished(), "it's stopping");
    assert_eq!(chat.hears(WorkerEvent::Stopped), Report::StopFinished);
    assert!(chat.is_unfinished(), "its agent is still there");

    chat.runs(Execution::without_an_agent());
    assert!(!chat.is_unfinished(), "the stopped queue stays dormant");
    assert!(chat.store.unfinished_chats(Some(&"w".into())).unwrap().is_empty());
    assert_eq!(chat.store.chats_to_stop(&"w".into()).unwrap(), [id()]);
}
