#![cfg(test)]

use std::path::{Path, PathBuf};

use client_core::{Connection, Restart};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{BranchName, Branches, Head, Seq, SessionId, SetupStatus};
use protocol::worker::{WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse};

use crate::dialing::NextHub;
use crate::support::{
    self, Follower, Gate, TestDaemon, assert_gapless, assistant_text, commit_settings, is_alive, pending_approval,
    read_all, started_pid, wait_for_approval, wait_for_setup, wait_for_turn_end, wait_until,
};

pub(crate) fn restart(daemon: &mut TestDaemon) {
    restart_then(daemon, Restart::Exited, || {});
}

/// A hub that goes by itself writes its cache file first, so the next knows all it knew.
pub(crate) fn update(daemon: &mut TestDaemon) {
    client_core::restart_hub(&daemon.client()).unwrap();
    wait_for_the_hub_to_go(daemon);
    daemon.start_hub();
}

fn restart_then(daemon: &mut TestDaemon, said: Restart, meanwhile: impl FnOnce()) {
    assert_eq!(client_core::restart_hub(&daemon.client()).unwrap(), said);
    meanwhile();
    wait_for_the_hub_to_go(daemon);
}

fn wait_for_the_hub_to_go(daemon: &mut TestDaemon) {
    let mut hub = daemon.hub.take().unwrap();
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
}

pub(crate) fn count(events: &[SessionEvent], wanted: impl Fn(&EventBody) -> bool) -> usize {
    events.iter().filter(|e| wanted(&e.body)).count()
}

/// The worker may have kept what the agent said before too, if the hub went before saying it had recorded it.
pub(crate) fn assert_one_agent_said_it_all_once(events: &[SessionEvent], said: &str) {
    assert_gapless(events);
    assert_eq!(assistant_text(events), said, "{events:#?}");
    assert_eq!(count(events, |b| matches!(b, EventBody::AgentStarted { .. })), 1, "{events:#?}");
    assert_eq!(count(events, |b| matches!(b, EventBody::AgentExited { .. })), 0, "{events:#?}");
    assert_eq!(count(events, |b| matches!(b, EventBody::TurnEnded { .. })), 1, "{events:#?}");
}

/// The old hub sees the start of the call and the new one gets its result and the end of the turn.
pub(crate) fn finish_during_restart(daemon: &mut TestDaemon, client: Connection, session: &SessionId) {
    let go = Gate::new(daemon, "go");
    let finished = daemon.path("finished");
    let script = format!("say:before; hang-until:{go}; say:after; finished:{}", finished.display());
    client.session_prompt(session, &script, None).unwrap();
    support::calls::wait_for_tool(&client, session);
    let before = read_all(&client, session);
    assert_eq!(assistant_text(&before), "before");
    let agent = started_pid(&before).unwrap();
    assert!(client.hub_status().unwrap().keeps_workers, "so the app knows it can restart this hub at once");
    drop(client);

    let desktop = local_hub::connect_running(daemon.runtime(), &daemon.paths(), "desktop").unwrap();
    desktop.restart_and_wait().unwrap();
    assert!(!local_hub::is_running(&daemon.paths()), "the old hub still holds the process lock");
    wait_for_the_hub_to_go(daemon);
    assert!(is_alive(agent), "the restart left the agent running");
    go.open();
    wait_until("the agent to send its result with the hub gone", || finished.exists());
    daemon.start_hub();

    let events = wait_for_turn_end(&daemon.client(), session, 1);
    assert_one_agent_said_it_all_once(&events, "beforeafter");
    assert_eq!(support::calls::results(&events), [("finished hanging".to_string(), false)]);
}

#[test]
fn a_restart_leaves_the_agent_at_work_and_the_next_hub_carries_on_with_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);

    finish_during_restart(&mut daemon, client, &session.id);

    let log =
        std::fs::read_to_string(protocol::paths::worker_log(&daemon.paths().worker_logs_dir, &workspace.instance_id));
    assert_eq!(log.unwrap().matches("\"event\":\"hub.admitted\"").count(), 2);
}

/// Another program takes the port the hub kept while it restarts, and the local worker, with no relay to fall back on,
/// finds the next hub by the address file it writes.
#[test]
fn a_local_worker_finds_a_hub_that_came_back_on_another_port() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let go = daemon.path("go");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{}; say:after", go.display()), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    drop(client);
    let kept = kept_loopback_port(&daemon);

    restart(&mut daemon);
    let _taken = hold_port(kept);
    daemon.start_hub();
    std::fs::write(&go, "").unwrap();

    let events = wait_for_turn_end(&daemon.client(), &session.id, 1);
    assert_one_agent_said_it_all_once(&events, "beforeafter");
    assert_ne!(kept_loopback_port(&daemon), kept, "the next hub bound another port");
    let log = protocol::paths::worker_log(&daemon.paths().worker_logs_dir, &workspace.instance_id);
    assert!(std::fs::read_to_string(log).unwrap().contains("\"event\":\"hub.moved\""), "it looked the hub up again");
}

fn kept_loopback_port(daemon: &TestDaemon) -> u16 {
    let file = daemon.paths().data_dir.join(protocol::paths::LOOPBACK_WORKER_ENDPOINT_FILE);
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    u16::try_from(kept["port"].as_u64().unwrap()).unwrap()
}

pub(crate) fn hold_port(port: u16) -> std::net::UdpSocket {
    waiting::thread::until_ok(support::TIMEOUT, || {
        std::net::UdpSocket::bind(("127.0.0.1", port)).map_err(|e| e.to_string())
    })
}

/// The next hub's tail has the message from its start, rather than from the next delta, so a chat shows it as it was.
#[test]
fn a_message_the_agent_is_writing_as_the_hub_restarts_is_whole_in_the_next_hub_s_tail() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    // Thinking until the test ends, so it's still writing once the next hub has started.
    let never = daemon.path("never");
    client.session_prompt(&session.id, &format!("think-until:{}:t", never.display()), None).unwrap();
    let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let mut before = Follower::default();
    before.drain_until(&subscription, "the agent to start thinking", |f| f.tail_text().contains("t2 "));
    drop((subscription, client));

    restart(&mut daemon);
    // Two more than it had said as the hub went, since the first of them may have been on its way already.
    let said = || std::fs::read_to_string(format!("{}.said", never.display())).map_or(0, |said| said.lines().count());
    let as_the_hub_went = said();
    wait_until("the agent to write with no hub there", || said() >= as_the_hub_went + 2);
    daemon.start_hub();

    let client = daemon.client();
    let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let mut after = Follower::default();
    let heard = before.tail_text().len();
    after.drain_until(&subscription, "the thinking to go on", |f| f.tail_text().len() > heard + 40);
    let tail = after.tail_text();
    let every_chunk = tail.split_whitespace().enumerate().all(|(i, chunk)| chunk == format!("t{i}"));
    assert!(every_chunk, "the next hub's tail of the message is missing what came before: {tail:?}");
}

#[test]
fn a_hub_crash_leaves_the_agent_running_and_the_next_hub_carries_on_with_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    // The hub may go before saying it has recorded this, so the next hub may hear it again.
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    drop(client);

    daemon.kill_hub();
    assert!(is_alive(agent), "the crash left the agent running");
    daemon.start_hub();

    let client = daemon.client();
    // The rest of the turn comes once the next hub has the worker back, so it's that hub that carries on with it.
    wait_until("the next hub to have the worker", || client.hub_status().unwrap().workers == 1);
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_one_agent_said_it_all_once(&events, "beforeafter");
    client.session_prompt(&session.id, "say:next", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);
    assert_eq!(count(&events, |b| matches!(b, EventBody::AgentStarted { .. })), 1, "{events:#?}");
    assert!(assistant_text(&events).ends_with("next"));
    assert_eq!(client.hub_status().unwrap().workers, 1, "the worker the last hub left");
}

#[test]
fn an_approval_open_as_the_hub_went_can_be_answered_by_the_next_hub() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace_planning(&client);
    client.session_prompt(&session.id, "tool:echo x > x.txt", None).unwrap();
    let approval = wait_for_approval(&client, &session.id);
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();

    let client = daemon.client();
    assert_eq!(pending_approval(&read_all(&client, &session.id)), Some(approval.clone()));
    let allow = protocol::fixtures::allow_once();
    client.session_decide(&session.id, &approval, allow).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_gapless(&events);
    assert_eq!(count(&events, |b| matches!(b, EventBody::AgentStarted { .. })), 1, "{events:#?}");
    assert!(PathBuf::from(workspace.path.unwrap()).join("x.txt").exists(), "the agent ran what was approved");
}

#[test]
fn an_idle_agent_is_carried_on_with_and_stops_with_the_next_hub() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    drop(client);

    restart(&mut daemon);
    daemon.start_hub();
    let client = daemon.client();
    client.session_prompt(&session.id, "say:second", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);
    assert_eq!(count(&events, |b| matches!(b, EventBody::AgentStarted { .. })), 1, "{events:#?}");
    assert_eq!(assistant_text(&events), "firstsecond");

    drop(client);
    daemon.stop_hub();
    wait_until("the agent to stop with the hub", || !is_alive(agent));
}

/// The worker's watch reads the branch while no hub records it. A stand-in for a hub rather than none lets the test
/// know the watch read it before the next hub came.
#[test]
fn the_next_hub_hears_of_a_branch_checked_out_after_the_last_one_went() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let on = |head: Head| move |branches: Option<&Branches>| branches.is_some_and(|branches| branches.head == head);
    let started_on = Head::Branch { name: workspace.branch.clone() };
    support::branches_once(&client, &workspace.id, "the branches to be known", on(started_on));
    drop(client);

    daemon.kill_hub();
    let mut stand_in = NextHub::admitting(&daemon.paths().data_dir);
    support::git(Path::new(&workspace.path.unwrap()), &["switch", "-q", "-c", "next-thing"]);
    let next_thing = Head::Branch { name: BranchName::from("next-thing") };
    stand_in.frame_until("the watch the last hub asked for to read the branch", |frame| match frame {
        WorkerFrame::Branches { branches } => (branches.head == next_thing).then_some(()),
        _ => None,
    });
    stand_in.close();
    daemon.start_hub();

    let client = daemon.client();
    support::branches_once(&client, &workspace.id, "the next hub to hear of the branch", on(next_thing));
}

#[test]
fn a_restart_waits_for_setup_and_the_worker_gets_a_prompt_sent_meanwhile_once() {
    let mut daemon = TestDaemon::start();
    let setting_up = Gate::new(&daemon, "setting-up");
    // A literal string, which takes the backslashes of a path on Windows as they are, and on one line, since git there
    // can check a file out with a carriage return at the end of each.
    commit_settings(&daemon, &format!("[scripts]\nsetup = '''{}; touch ready.txt'''\n", setting_up.shell_wait()));
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    wait_until("the setup to start", || client.hub_status().unwrap().running_setups == 1);

    restart_then(&mut daemon, Restart::Finishing, || {
        client.session_prompt(&session.id, "say:ready", None).unwrap();
        setting_up.open();
    });
    assert!(PathBuf::from(workspace.path.clone().unwrap()).join("ready.txt").exists(), "it went once setup was done");
    daemon.start_hub();
    let next = daemon.client();
    assert_eq!(wait_for_setup(&next, &workspace.id), SetupStatus::Succeeded);
    let events = wait_for_turn_end(&next, &session.id, 1);
    assert_one_agent_said_it_all_once(&events, "ready");
}

/// `roundhouse hub stop` says it stops the agents, so it does, rather than leave them running with no hub.
#[test]
fn a_stop_while_a_restart_waits_for_a_setup_script_stops_the_agents() {
    let mut daemon = TestDaemon::start();
    let agent = an_agent_at_work_while_a_restart_waits(&daemon);

    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();

    daemon.hub.take().unwrap().wait().unwrap();
    wait_until("the agent to stop with the hub", || !is_alive(agent));
}

/// Whoever sends a signal, such as systemd, can't say whether another hub is coming.
#[test]
fn a_signal_while_a_restart_waits_for_a_setup_script_stops_the_agents() {
    let mut daemon = TestDaemon::start();
    let agent = an_agent_at_work_while_a_restart_waits(&daemon);

    daemon.stop_hub();

    wait_until("the agent to stop with the hub", || !is_alive(agent));
}

/// Returns the agent's PID. The hub goes only once the script ends, which is long after the test.
fn an_agent_at_work_while_a_restart_waits(daemon: &TestDaemon) -> u32 {
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:before; hang", None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    commit_settings(daemon, "[scripts]\nsetup = \"sleep 30\"\n");
    test_hub::create_workspace(&client, &workspace.project_id).unwrap();
    wait_until("the setup to start", || client.hub_status().unwrap().running_setups == 1);
    assert_eq!(client_core::restart_hub(&client).unwrap(), Restart::Finishing);
    agent
}

/// The worker lets go, so the next hub isn't sent again what the last one recorded.
#[test]
fn a_worker_lets_go_of_what_its_hub_said_it_recorded() {
    let mut daemon = TestDaemon::start();
    // Its agent would say how full its context is after its turn ends, which could come after the hub last said what
    // it recorded, and be kept for the next hub, rightly.
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    std::fs::write(daemon.agent_state().join("no-context"), "").unwrap();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    drop(client);
    restart(&mut daemon);

    let mut next = NextHub::admitting(&daemon.paths().data_dir);
    // What a worker kept comes straight after the hello's reply, so it would come before the reply to this call.
    let running = next.call(2, WorkerRequest::RunningAgents);
    assert!(
        matches!(&running, WorkerOutcome::Response(WorkerResponse::RunningAgents(reply)) if reply.agents.len() == 1),
        "{running:?}"
    );
    assert_eq!(next.call(3, WorkerRequest::Stop), WorkerOutcome::Response(WorkerResponse::Ok));
    next.close();
}

/// The next hub reaches it, so an update doesn't end the agents of a worker an earlier build left listening on a
/// socket.
#[cfg(unix)]
#[test]
fn a_local_worker_an_earlier_build_left_listening_is_reached_by_the_next_hub() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    drop(client);
    let instance = daemon.paths().instances_dir.join(workspace.instance_id.to_string());
    let record = instance.join(protocol::paths::WORKER_RECORD_FILE);
    let worker = process::ProcessRecord::read(&record).expect("the hub's worker record");
    // Which stops its worker, and forgets it dialed, as of an instance whose worker an earlier build started.
    daemon.stop_hub();
    wait_until("the hub's worker to stop", || !worker.is_running());
    let logged_before = std::fs::metadata(daemon.hub_log()).unwrap().len();

    let listening =
        crate::attaching::start_listening(crate::support::test_worker(), &daemon.path("workspaces"), &instance);
    daemon.start_hub();

    let logged = || {
        let logged = std::fs::read(daemon.hub_log()).unwrap();
        String::from_utf8_lossy(&logged[usize::try_from(logged_before).unwrap()..]).into_owned()
    };
    wait_until("the hub to reach the worker", || logged().contains("\"event\":\"recovery.worker_connected\""));
    assert!(!logged().contains("recovery.worker_unreached"), "{}", logged());
    wait_until("the hub to end the worker it had no use for", || !is_alive(listening.pid));
}
