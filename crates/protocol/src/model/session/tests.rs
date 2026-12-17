use serde_json::json;

use super::*;
use crate::model::{FollowUntil, QueuedCompaction, QueuedPrompt};
use crate::prompt::{Prompt, PromptFrom};

#[test]
fn an_agent_with_only_waits_in_the_background_isnt_counted_as_running() {
    use SessionStatus::{Background, Idle, Running, WaitingApproval};
    let task = |id: &str, kind| AgentTask::new(id, kind);
    let (wait, other_wait, command) =
        (task("w", TaskKind::Wait), task("x", TaskKind::Wait), task("c", TaskKind::Command));

    assert!(!Background.counts_as_running(std::slice::from_ref(&wait)));
    assert!(!Background.counts_as_running(&[wait.clone(), other_wait]));
    assert!(Background.counts_as_running(&[wait.clone(), command.clone()]));
    assert!(Background.counts_as_running(&[command]));
    assert!(Background.counts_as_running(&[]), "nothing says it only waits");
    for in_a_turn in [Running, WaitingApproval] {
        assert!(in_a_turn.counts_as_running(std::slice::from_ref(&wait)), "{in_a_turn:?}");
    }
    assert!(!Idle.counts_as_running(&[]));
}

fn session(status: &str) -> Session {
    Session {
        status: serde_json::from_value(json!(status)).unwrap(),
        last_seq: Seq::new(4),
        ..crate::fixtures::session("s")
    }
}

/// A session reads its open follows as the hub's store writes them, with a `call` the CLI didn't say as null.
#[test]
fn a_session_has_its_open_follows() {
    let mut said = serde_json::to_value(session("background")).unwrap();
    said["follows"] = json!([{
        "id": "a", "session_id": "s", "workspace_id": "w", "number": 7, "call": null, "until": "checks",
        "started_at_ms": 1, "kind": "pull_requests",
    }]);

    let following: Session = serde_json::from_value(said).unwrap();

    assert_eq!(session("idle").follows, []);
    let [follow] = following.follows.try_into().unwrap();
    let followed = crate::fixtures::pull_requests_of(&follow);
    assert_eq!((followed.number, &follow.call, followed.until, follow.ended), (7, &None, FollowUntil::Checks, None));
}

/// Closing the chat would stop either, so it asks first.
#[test]
fn a_chat_has_work_going_on_while_its_agent_works_or_it_follows_something() {
    let following = Session { follows: vec![crate::fixtures::pull_request_wait("f")], ..session("idle") };

    assert!(!session("idle").has_work_going_on());
    assert!(session("running").has_work_going_on());
    assert!(following.has_work_going_on(), "idle, with a follow");
}

#[test]
fn each_status_is_in_the_groups_that_say_what_its_agent_is_doing() {
    use SessionStatus::{Background, Idle, Interrupted, Running, Unknown, WaitingApproval};
    let groups = |status: SessionStatus| {
        [status.in_turn(), status.is_active(), status.is_working(), status.between_turns(), status.is_done()]
    };

    // In a turn, active, working, between turns, done.
    assert_eq!(groups(Idle), [false, false, false, true, true]);
    assert_eq!(groups(Running), [true, true, true, false, false]);
    assert_eq!(groups(WaitingApproval), [true, true, false, false, false]);
    assert_eq!(groups(Interrupted), [false, false, false, false, true]);
    assert_eq!(groups(Background), [false, true, false, true, false]);
    assert_eq!(groups(Unknown), [false; 5]);
}

#[test]
fn a_compaction_waits_for_the_turn_and_every_prompt_to_be_taken_and_needs_a_conversation() {
    use AskingToCompact::{AfterTheTurn, NothingToCompact, Now, QueuedAlready};
    let says = |status, untaken: &[Seq], agent_opened| Session {
        untaken: Some(untaken.to_vec()),
        agent_opened: Some(agent_opened),
        ..session(status)
    };
    assert_eq!(says("idle", &[], true).asking_to_compact(), Now);
    assert_eq!(says("running", &[], true).asking_to_compact(), AfterTheTurn);
    assert_eq!(says("idle", &[Seq::new(5)], true).asking_to_compact(), AfterTheTurn, "a prompt on its way");
    assert_eq!(says("idle", &[], false).asking_to_compact(), NothingToCompact);
    assert_eq!(session("running").asking_to_compact(), AfterTheTurn, "a record that doesn't say still says when");
    assert_eq!(session("idle").asking_to_compact(), Now, "and is asked otherwise");
    let compaction = QueuedPrompt {
        intent: None,
        client_msg_id: "c".into(),
        prompt: Prompt::new("/compact"),
        from: PromptFrom::Person,
        compaction: Some(QueuedCompaction { keeping: None }),
    };
    let queued = Session { queued: vec![compaction], ..says("running", &[], true) };
    assert_eq!(queued.asking_to_compact(), QueuedAlready);
}

#[test]
fn the_agent_stops_short_by_going_away_mid_turn_or_by_failing_a_turn() {
    use SessionStatus::{Background, Idle, Interrupted, Running, WaitingApproval};
    let chat = |status, reply_outcome| Session { status, reply_outcome, ..crate::fixtures::session("s") };

    assert!(chat(Interrupted, None).stopped_short());
    assert!(chat(Interrupted, Some(TurnOutcome::Success)).stopped_short());
    assert!(chat(Idle, Some(TurnOutcome::Error)).stopped_short());
    assert!(chat(Background, Some(TurnOutcome::Error)).stopped_short(), "with work left going in the background");

    for started_again in [Running, WaitingApproval] {
        assert!(!chat(started_again, Some(TurnOutcome::Error)).stopped_short(), "{started_again:?}");
    }
    for ended in [None, Some(TurnOutcome::Success), Some(TurnOutcome::Cancelled), Some(TurnOutcome::Unknown)] {
        assert!(!chat(Idle, ended).stopped_short(), "{ended:?}");
    }
    assert!(!chat(SessionStatus::Unknown, Some(TurnOutcome::Error)).stopped_short(), "claims nothing it can't tell");
}

#[test]
fn a_chat_has_a_reply_once_a_turn_has_ended_whether_or_not_it_s_read() {
    let new = crate::fixtures::session("s");
    let replied = Session { reply_seq: Seq::FIRST, ..new.clone() };
    let read = Session { read_seq: Seq::FIRST, ..replied.clone() };

    assert_eq!([new.has_reply(), replied.has_reply(), read.has_reply()], [false, true, true]);
    assert_eq!([replied.unread(), read.unread()], [true, false]);
}

#[test]
fn the_chat_last_worked_in_is_the_one_last_sent_something_or_of_two_at_once_the_one_made_last() {
    let chat = |id: &str, created_at_ms, user_active_at_ms| Session {
        created_at_ms,
        user_active_at_ms,
        ..crate::fixtures::session(id)
    };

    let older_but_sent_to = [chat("older", 1, Some(9)), chat("newer", 5, None)];
    assert_eq!(Session::last_worked_in(&older_but_sent_to).map(|c| &c.id), Some(&older_but_sent_to[0].id));
    let at_once = [chat("made-first", 3, Some(5)), chat("made-last", 5, None)];
    assert_eq!(Session::last_worked_in(&at_once).map(|c| &c.id), Some(&at_once[1].id));
    assert!(Session::last_worked_in(&[]).is_none());
}

#[test]
fn switching_requires_all_work_to_have_stopped_even_after_an_interruption() {
    use SwitchBlock::{Background, Queue, Turn, Unavailable};

    for status in ["idle", "interrupted"] {
        let chat = session(status);
        assert_eq!(chat.switch_block(), None);
        let approval = OpenApproval { seq: Seq::FIRST, approval_id: "a".into() };
        assert_eq!(Session { open_approvals: vec![approval], ..chat.clone() }.switch_block(), Some(Turn));
        let follow = crate::fixtures::pull_request_wait("f");
        assert_eq!(Session { follows: vec![follow], ..chat.clone() }.switch_block(), Some(Background));
        let task = AgentTask::new("t", TaskKind::Command);
        assert_eq!(Session { background_tasks: vec![task], ..chat.clone() }.switch_block(), Some(Background));
        assert_eq!(Session { untaken: Some(vec![Seq::FIRST]), ..chat.clone() }.switch_block(), Some(Queue));
        assert_eq!(Session { closed_at_ms: Some(1), ..chat }.switch_block(), Some(Unavailable));
    }
    assert_eq!(session("running").switch_block(), Some(Turn));
    assert_eq!(session("waiting_approval").switch_block(), Some(Turn));
    assert_eq!(session("background").switch_block(), Some(Background));
    assert_eq!(session("unknown").switch_block(), Some(Unavailable));
}
