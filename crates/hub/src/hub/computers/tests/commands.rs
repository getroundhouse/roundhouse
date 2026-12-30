use protocol::client::reader::{Command, CommandState as State};
use protocol::computer::{Answer, Asked, ComputerAccessClient, End, Refusal};
use protocol::event::CommandEnd;
use protocol::model::{ClientDevice, StoppedBy};
use tokio::runtime::Handle;

use super::super::{CommandState, CommandView, Ran};
use super::{Desk, Settled, Working, refused};

fn end(command: Command) -> CommandEnd {
    let State::Ended(ended) = command.state else { panic!("not ended: {:?}", command.state) };
    ended.end
}

fn finished(view: &CommandView) -> (End, String) {
    let CommandState::Done(Ran::Finished(result)) = &view.state else { panic!("not finished: {:?}", view.state) };
    (result.end.clone(), String::from_utf8(result.stdout.as_slice().to_vec()).unwrap())
}

#[tokio::test]
async fn a_command_runs_once_a_person_at_another_client_allows_it_and_the_next_asks_again() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;

    let (ran, (request, ran_before)) = tokio::join!(work.run("call-1", &desk, "touch ran && echo done"), async {
        let (id, request) = work.waiting().await;
        let ran_before = desk.has("ran");
        work.answer(&id, Answer::RunOnce).await.unwrap();
        (request, ran_before)
    });
    let (again, ()) = tokio::join!(work.run("call-2", &desk, "touch another"), work.says(Answer::Deny));

    let on = ClientDevice { id: "studio".into(), name: "Studio".into() };
    let cwd = desk.home().to_str().unwrap().to_owned();
    assert_eq!(request.prompt_from, None);
    assert_eq!(request.hub, work.hub.this_machine().await);
    assert_eq!(request.asked, Asked::Run { on, command: "touch ran && echo done".into(), cwd: cwd.clone() });
    assert!(!ran_before, "it waits for the person");
    assert_eq!(finished(&ran.unwrap()), (End::Exit(0), "done\n".to_owned()));
    assert_eq!(refused(again), Refusal::Declined);
    assert!(!desk.has("another"));
    let declined = CommandEnd::Refused { refusal: Refusal::Declined };
    let [first, second] = work.items().try_into().unwrap();
    assert_eq!(first.folder.as_ref(), Some(&cwd));
    assert_eq!(second.folder.as_ref(), Some(&cwd));
    assert_eq!((end(first), end(second)), (CommandEnd::Exited { status: 0 }, declined));
}

#[tokio::test]
async fn commands_allowed_for_the_chat_run_there_until_the_permission_is_revoked() {
    let work = Working::new().await;
    let (studio, laptop) = (Desk::allowing(&work.hub, "studio").await, Desk::allowing(&work.hub, "laptop").await);
    let (first, ()) = tokio::join!(work.run("call-1", &studio, "echo one"), work.says(Answer::CommandsForChat));
    let second = work.run("call-2", &studio, "echo two").await.unwrap();
    let asked_by_then = work.requests().len();
    let (elsewhere, ()) = tokio::join!(work.run("call-3", &laptop, "touch ran"), work.says(Answer::Deny));

    let phone = ComputerAccessClient::new(work.hub.seven_for_test("phone", Handle::current()));
    let permissions = phone.permissions().snapshot().await.unwrap();
    let grant = permissions.grants[0].clone();
    phone.revoke(grant.id.clone()).await.unwrap().unwrap();
    phone.revoke(grant.id).await.unwrap().unwrap();
    let (revoked, ()) = tokio::join!(work.run("call-4", &studio, "touch ran"), work.says(Answer::Deny));

    assert_eq!(finished(&first.unwrap()).1, "one\n");
    assert_eq!(finished(&second).1, "two\n");
    assert_eq!(asked_by_then, 1, "the second needn't ask");
    assert_eq!(permissions.grants.len(), 1);
    assert_eq!((grant.chat, grant.device), (work.chat.clone(), "studio".into()));
    assert_eq!(grant.computer, "Studio");
    assert_eq!((refused(elsewhere), refused(revoked)), (Refusal::Declined, Refusal::Declined));
    assert!(!studio.has("ran") && !laptop.has("ran"));
}

#[tokio::test]
async fn a_request_lapses_as_its_computer_disconnects_or_its_access_changes() {
    let work = Working::new().await;
    let mut desk = Desk::allowing(&work.hub, "studio").await;

    let (disconnected, ()) = tokio::join!(work.run("call-1", &desk, "touch ran"), async {
        work.waiting().await;
        desk.disconnect(&work.hub).await;
    });
    desk.reconnect(&work.hub).await;
    let (off, ()) = tokio::join!(work.run("call-2", &desk, "touch ran"), async {
        work.waiting().await;
        desk.allow(None).await;
    });
    desk.allow(Some("second")).await;
    let (changed, ()) = tokio::join!(work.run("call-3", &desk, "touch ran"), async {
        work.waiting().await;
        desk.allow(Some("third")).await;
    });

    assert_eq!(refused(disconnected), Refusal::NotConnected);
    assert_eq!(refused(off), Refusal::AccessOff);
    assert_eq!(refused(changed), Refusal::TargetChanged);
    let requests = work.requests();
    assert_eq!(requests.iter().map(|(.., settled)| *settled).collect::<Vec<_>>(), [Some(Settled::Withdrawn); 3]);
    for (id, ..) in requests {
        assert_eq!(work.answer(&id, Answer::RunOnce).await, Err(Refusal::Expired));
    }
    assert!(!desk.has("ran"));
}

/// Turning access off and on is how a person takes back everything they allowed there.
#[tokio::test]
async fn new_access_starts_with_no_permissions() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;
    let (first, ()) = tokio::join!(work.run("call-1", &desk, "echo one"), work.says(Answer::CommandsForChat));
    first.unwrap();

    desk.allow(None).await;
    let off = work.run("call-2", &desk, "touch ran").await.err();
    desk.allow(Some("second")).await;
    let (on_again, ()) = tokio::join!(work.run("call-3", &desk, "touch ran"), work.says(Answer::Deny));

    assert_eq!(off, Some(Refusal::AccessOff));
    assert_eq!(refused(on_again), Refusal::Declined);
    assert!(!desk.has("ran"));
}

#[tokio::test]
async fn a_repeated_call_runs_its_command_once() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;
    let command = "echo ran >> times";

    let (first, meanwhile, ()) = tokio::join!(
        work.run("call-1", &desk, command),
        work.run("call-1", &desk, command),
        work.says(Answer::RunOnce),
    );
    let later = work.run("call-1", &desk, command).await.unwrap();

    let (first, meanwhile) = (first.unwrap(), meanwhile.unwrap());
    assert_eq!((&first.id, &first.id), (&meanwhile.id, &later.id));
    assert_eq!(finished(&later).0, End::Exit(0));
    assert_eq!(desk.read("times"), "ran\n");
    assert_eq!((work.requests().len(), work.items().len()), (1, 1));
}

/// As an agent's CLI could that numbers its calls afresh, and gives a number it used before to another command.
#[tokio::test]
async fn a_key_used_again_for_another_command_never_answers_with_the_first_ones_result() {
    let work = Working::new().await;
    let (studio, laptop) = (Desk::allowing(&work.hub, "studio").await, Desk::allowing(&work.hub, "laptop").await);
    let (first, ()) = tokio::join!(work.run("call-1", &studio, "echo first"), work.says(Answer::RunOnce));

    let (another, ()) = tokio::join!(work.run("call-1", &studio, "echo another"), work.says(Answer::RunOnce));
    let (elsewhere, ()) = tokio::join!(work.run("call-1", &laptop, "echo first"), work.says(Answer::Deny));

    let (first, another) = (first.unwrap(), another.unwrap());
    assert_ne!(first.id, another.id);
    assert_eq!((finished(&first).1, finished(&another).1), ("first\n".to_owned(), "another\n".to_owned()));
    assert_eq!(refused(elsewhere), Refusal::Declined, "each is asked about");
}

/// The hub has forgotten the first, as after a restart, and the desktop hasn't.
#[tokio::test]
async fn a_command_its_computer_already_did_under_other_access_isnt_taken_for_this_one() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;
    let (first, ()) = tokio::join!(work.run("call-1", &desk, "echo ran >> times"), work.says(Answer::RunOnce));
    first.unwrap();
    work.hub.computers.commands.forget_all();
    desk.allow(Some("second")).await;

    let (again, ()) = tokio::join!(work.run("call-1", &desk, "echo ran >> times"), work.says(Answer::RunOnce));

    assert_eq!(refused(again), Refusal::TargetChanged);
    assert_eq!(desk.read("times"), "ran\n");
    let ends: Vec<_> = work.items().into_iter().map(end).collect();
    assert_eq!(ends, [CommandEnd::Lost { started: false }], "it doesn't say that nothing ran");
}

const WAITS: &str = "touch started; while [ ! -e go ]; do sleep 0.05; done; echo done >> times; cat times";

#[tokio::test]
async fn a_running_command_finishes_through_a_disconnect_and_its_result_comes_back_once_reconnected() {
    let work = Working::new().await;
    let mut desk = Desk::allowing(&work.hub, "studio").await;
    let (id, ()) = tokio::join!(work.run("call-0", &desk, "true"), work.says(Answer::CommandsForChat));
    id.unwrap();

    let started = tokio::spawn(work.run("call-1", &desk, WAITS));
    waiting::task::wait("it to start", || desk.has("started")).await;
    desk.disconnect(&work.hub).await;
    desk.write("go");
    waiting::task::wait("it to finish", || desk.has("times")).await;
    desk.reconnect(&work.hub).await;

    let result = waiting::task::for_signal("the result", started).await.unwrap().unwrap();
    assert_eq!(finished(&result), (End::Exit(0), "done\n".to_owned()));
    assert_eq!(desk.read("times"), "done\n", "it ran once");
}

/// A stop request can outlast the call that made it. The original job can still finish or be stopped when
/// the computer comes back.
#[tokio::test]
async fn stopping_while_offline_ends_the_same_job_after_reconnect() {
    stop_offline(false).await;
}

#[tokio::test]
async fn stopping_while_offline_keeps_the_result_of_a_job_that_ended_before_reconnect() {
    stop_offline(true).await;
}

async fn stop_offline(finished_offline: bool) {
    let work = Working::new().await;
    let mut desk = Desk::allowing(&work.hub, "studio").await;
    let command = "echo $$ >> times; until [ -e go ]; do sleep 0.05; done";
    let (first, id) = tokio::join!(work.run("call", &desk, command), async {
        work.says(Answer::RunOnce).await;
        waiting::task::wait("it to start", || desk.has("times") && desk.read("times").ends_with('\n')).await;
        desk.disconnect(&work.hub).await;
        let id = work.hub.computers.commands.only_running();
        tokio::time::pause();
        let stopped = work.hub.stop_computer_command(&work.chat, &id).await.unwrap();
        tokio::time::resume();
        assert!(!matches!(stopped.state, CommandState::Done(_)), "{:?}", stopped.state);
        id
    });
    assert_eq!(first.unwrap().id, id);
    if finished_offline {
        let pid = desk.read("times").trim().parse().unwrap();
        desk.write("go");
        waiting::task::wait("it to finish offline", || !process::group_running(pid)).await;
    }
    desk.reconnect(&work.hub).await;
    let result = work.hub.computer_command(&work.chat, &id);
    let result = waiting::task::for_signal("the original job to end", result).await.unwrap();

    let expected = if finished_offline { End::Exit(0) } else { End::Signalled };
    assert_eq!(finished(&result).0, expected);
    assert_eq!(desk.read("times").lines().count(), 1);
}

#[tokio::test]
async fn what_became_of_a_command_is_unknown_once_its_computer_has_forgotten_it() {
    for confirmed in [false, true] {
        let work = Working::new().await;
        let desk = Desk::allowing(&work.hub, "studio").await;
        let (lost, _restarted) = tokio::join!(work.run("call-1", &desk, "touch started; sleep 600"), async {
            let (request, _) = work.waiting().await;
            // Keep the first reply's timer still until the process has actually started.
            tokio::time::pause();
            let marker = desk.home().join("started");
            let started = tokio::task::spawn_blocking(move || waiting::thread::wait("it to start", || marker.exists()));
            work.answer(&request, Answer::RunOnce).await.unwrap();
            started.await.unwrap();
            let id = work.hub.computers.commands.only_running();
            let command = work.hub.computers.commands.of(&work.chat, &id).unwrap();
            if confirmed {
                let mut state = command.state.subscribe();
                let running = state.wait_for(|state| matches!(state, CommandState::Running));
                drop(waiting::task::for_signal("the computer to confirm it started", running).await.unwrap());
            } else {
                assert!(matches!(*command.state.borrow(), CommandState::Starting));
            }
            desk.disconnect(&work.hub).await;
            tokio::time::resume();
            // As after the desktop restarts, with the access it saved.
            Desk::allowing(&work.hub, "studio").await
        });

        if confirmed {
            assert!(matches!(lost.unwrap().state, CommandState::Done(Ran::LostAfterStart)));
        } else {
            assert_eq!(refused(lost), Refusal::OutcomeUnknown);
        }
        let [item] = work.items().try_into().unwrap();
        assert_eq!(end(item), CommandEnd::Lost { started: confirmed });
    }
}

#[tokio::test]
async fn stopping_ends_a_running_command_and_withdraws_one_nobody_has_allowed() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;
    let (withdrawn, ()) = tokio::join!(work.run("call-1", &desk, "touch ran"), async {
        work.waiting().await;
        work.hub.stop_computer_command(&work.chat, &work.hub.computers.commands.only_running()).await.unwrap();
    });
    let running = work.run("call-2", &desk, "echo begun; touch started; sleep 600");
    let (stopped, ()) = tokio::join!(running, async {
        work.says(Answer::RunOnce).await;
        waiting::task::wait("it to start", || desk.has("started")).await;
        let id = work.hub.computers.commands.only_running();
        assert!(work.hub.stop_computer_command(&"another".into(), &id).await.is_none());
        work.hub.stop_computer_command(&work.chat, &id).await.unwrap();
    });

    assert!(matches!(withdrawn.unwrap().state, CommandState::Done(Ran::Stopped)));
    assert_eq!(finished(&stopped.unwrap()), (End::Signalled, "begun\n".to_owned()));
    assert_eq!(work.requests()[0].2, Some(Settled::Withdrawn));
    let ends: Vec<_> = work.items().into_iter().map(end).collect();
    assert_eq!(ends, [CommandEnd::CalledOff, CommandEnd::Stopped]);
    assert!(!desk.has("ran"));
}

#[tokio::test]
async fn stopping_the_chat_stops_work_and_refuses_a_late_call_even_with_permission() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.hub, "studio").await;
    let other = Desk::allowing(&work.hub, "laptop").await;
    let running = tokio::spawn(work.run("call-1", &desk, "touch started; sleep 600"));
    work.says(Answer::CommandsForChat).await;
    waiting::task::wait("the command to start", || desk.has("started")).await;

    let waiting = tokio::spawn(work.run("call-2", &other, "touch ran"));
    work.waiting().await;
    let late = work.run("call-3", &desk, "touch ran");
    work.hub.stop_chat(work.chat.clone(), StoppedBy::Person).await.unwrap();
    let refused = late.await.err();
    let stopped = waiting::task::for_signal("the running command to stop", running).await.unwrap().unwrap();
    let withdrawn = waiting::task::for_signal("the request to lapse", waiting).await.unwrap().unwrap();

    assert_eq!(refused, Some(Refusal::ChatUnavailable));
    assert_eq!(finished(&stopped).0, End::Signalled);
    assert!(matches!(withdrawn.state, CommandState::Done(Ran::Stopped)));
    assert_eq!(work.requests()[1].2, Some(Settled::Withdrawn));
    let ends: Vec<_> = work.items().into_iter().map(end).collect();
    assert_eq!(ends, [CommandEnd::Stopped, CommandEnd::CalledOff]);
    assert!(!desk.has("ran") && !other.has("ran"));
}
