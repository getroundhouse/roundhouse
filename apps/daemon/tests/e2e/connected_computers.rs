//! A real hub and worker run commands on a client connected the same way as the desktop.

#![cfg(test)]

use std::path::Path;

use client_core::{Connection, Introduction, Serves};
use client_endpoint::{ClientKey, Route};
use computer_host::{Commands, Host};
use process::testing::WholeEnvironment;
use protocol::computer::{Answer, ComputerAccessClient, Refusal};
use protocol::event::{CommandEnd, EventBody};
use protocol::model::ChatId;
use serde_json::{Value, json};

use crate::support::{TestDaemon, calls, latest_started_pid, wait_for_approval, wait_until};

/// A desktop on this machine whose person lets the hub use it, until it's dropped.
struct Desk {
    host: Host,
    connection: Connection,
}

impl Desk {
    fn local(daemon: &TestDaemon, home: &Path) -> Self {
        Self::connected(daemon, home, |intro| {
            local_hub::connect_local(daemon.runtime(), &daemon.paths(), intro).unwrap()
        })
    }

    fn connected(daemon: &TestDaemon, home: &Path, dial: impl FnOnce(Introduction) -> Connection) -> Self {
        let machine = WholeEnvironment::for_a_test(home).given().with("SHELL", "/bin/sh");
        let host = Host::new(Commands::new(machine, home.to_path_buf()));
        host.allow(Some(client_core::new_access_id()));
        let answers = host.clone();
        let serves = Serves::new(move |device| answers.answering(device));
        let introduction = Introduction::on("desktop", "Studio").serving(Some(serves));
        let connection = dial(introduction);
        host.advertise(daemon.runtime(), connection.application_client::<ComputerAccessClient>().unwrap());
        Self { host, connection }
    }
}

/// The ID of the one computer the chat's agent is told of, and what else it's told of it.
fn listed(daemon: &TestDaemon, client: &Connection, chat: &ChatId, turn: usize) -> Option<(String, Value)> {
    let listed = calls::run(daemon, client, chat, "mcp:roundhouse/list_computers {}", turn);
    let [(said, false)] = listed.as_slice() else { panic!("one call that worked: {listed:?}") };
    let mut listed: Value = serde_json::from_str(said).unwrap();
    let computers = listed["computers"].as_array_mut().unwrap();
    assert!(computers.len() < 2, "{computers:?}");
    let computer = computers.pop()?;
    Some((computer["id"].as_str().unwrap().to_owned(), computer))
}

/// Has the chat's agent list computers until the desktop is on the list, or isn't. Returns the last turn.
fn listing(
    daemon: &TestDaemon,
    client: &Connection,
    chat: &ChatId,
    mut turn: usize,
    there: bool,
) -> (usize, Option<(String, Value)>) {
    let mut found = None;
    wait_until("the hub to hear of the change", || {
        turn += 1;
        found = listed(daemon, client, chat, turn);
        found.is_some() == there
    });
    (turn, found)
}

fn failed_with(results: &[(String, bool)], refusal: Refusal) -> bool {
    matches!(results, [(said, true)] if said.contains(&refusal.to_string()))
}

/// The chat has Full access, which allows nothing on the desktop.
#[test]
fn an_agent_runs_an_approved_command_on_a_desktop_its_person_connected() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("note.txt"), "synthetic").unwrap();
    let (_, chat) = daemon.workspace(&client);
    let alone = listed(&daemon, &client, &chat.id, 1);
    let mode = test_hub::listed_chat(&client, &chat.id).agent.mode;

    let key = ClientKey::make();
    let link = client.pairing_start().unwrap().link;
    let paired = client_dial::pair(daemon.runtime(), &link, &key, Route::Any, "Studio").unwrap();
    let desk = Desk::connected(&daemon, home.path(), |intro| {
        client_dial::connect_as(daemon.runtime(), &paired, &key, Route::Any, intro).unwrap()
    });
    let (turn, found) = listing(&daemon, &client, &chat.id, 1, true);
    let (id, computer) = found.unwrap();
    assert_eq!(id, key.public());
    assert_eq!(computer["name"], "Studio");
    assert_eq!(computer["prompt_sent_from"], false);
    let command = |command: &str| {
        let asked = json!({"computer":id, "command":command, "reason":"Read the note"});
        format!("mcp:roundhouse/run_on_computer {asked}")
    };
    let asking = |script: &str, turn, answer| calls::run_asking(&daemon, &client, &chat.id, (script, turn), answer);
    let ran = asking(&command("cat note.txt"), turn + 1, Answer::RunOnce);
    let denied = asking(&command("touch made"), turn + 2, Answer::Deny);
    let allowed = asking(&command("echo granted"), turn + 3, Answer::CommandsForChat);
    calls::ask_computer(&daemon, &client, &chat.id, &command("echo again"), turn + 4);
    let again = calls::ended(&daemon, &client, &chat.id, turn + 4);

    desk.host.allow(None);
    let (turn, _) = listing(&daemon, &client, &chat.id, turn + 4, false);
    calls::ask_computer(&daemon, &client, &chat.id, &command("cat note.txt"), turn + 1);
    let off = calls::ended(&daemon, &client, &chat.id, turn + 1);
    desk.host.allow(Some(client_core::new_access_id()));
    let (turn, _) = listing(&daemon, &client, &chat.id, turn + 1, true);
    drop(desk.connection);
    listing(&daemon, &client, &chat.id, turn, false);

    assert_eq!(alone, None, "the hub's own machine isn't one until its person says so");
    assert_eq!(mode, protocol::fixtures::full_access());
    for (results, expected) in [(&allowed, "granted"), (&again, "again")] {
        let [(said, false)] = results.as_slice() else { panic!("one call that worked: {results:?}") };
        let reply: Value = serde_json::from_str(said).unwrap();
        assert_eq!(reply["stdout"], format!("{expected}\n"));
    }
    let [(ran, false)] = ran.as_slice() else { panic!("one call that worked: {ran:?}") };
    let ran: Value = serde_json::from_str(ran).unwrap();
    assert_eq!(ran["computer"]["id"], id);
    assert_eq!(ran["computer"]["name"], computer["name"]);
    assert_eq!((&ran["state"], &ran["stdout"]), (&json!("finished"), &json!("synthetic")));
    assert!(failed_with(&denied, Refusal::Declined), "{denied:?}");
    assert!(!home.path().join("made").exists());
    assert!(failed_with(&off, Refusal::AccessOff), "{off:?}");
}

#[test]
fn restarting_before_approval_withdraws_the_request_and_the_same_agent_can_ask_again() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let home = tempfile::tempdir().unwrap();
    let (_, chat) = daemon.workspace(&client);
    let desk = Desk::local(&daemon, home.path());
    let (turn, found) = listing(&daemon, &client, &chat.id, 0, true);
    let command = |computer: String, script: &str| {
        let asked = json!({"computer":computer, "command":script, "reason":"Check the tide"});
        format!("mcp:roundhouse/run_on_computer {asked}")
    };
    calls::ask_computer(&daemon, &client, &chat.id, &command(found.unwrap().0, "touch first"), turn + 1);
    let waiting = wait_for_approval(&client, &chat.id);
    let agent = latest_started_pid(&daemon.events(&chat.id)).unwrap();

    daemon.restart_hub();
    drop((client, desk));
    let client = daemon.client();
    let events = daemon.wait_for_turn_end(&client, &chat.id, turn + 1);
    assert!(events.iter().any(|event| matches!(&event.body,
        EventBody::ApprovalResolved { approval_id, decision: None, .. } if *approval_id == waiting
    )));
    assert!(test_hub::open_approvals(&client, &chat.id).is_empty());
    let access = client.application_client::<ComputerAccessClient>().unwrap();
    let late = daemon.runtime().block_on(async { access.decide(chat.id.clone(), waiting, Answer::RunOnce).await });
    assert_eq!(late.unwrap(), Err(Refusal::Expired));

    let _desk = Desk::local(&daemon, home.path());
    let (turn, found) = listing(&daemon, &client, &chat.id, turn + 1, true);
    let next = command(found.unwrap().0, "touch second");
    let ran = calls::run_asking(&daemon, &client, &chat.id, (&next, turn + 1), Answer::RunOnce);

    assert!(matches!(ran.as_slice(), [(_, false)]), "{ran:?}");
    assert!(!home.path().join("first").exists());
    assert!(home.path().join("second").exists());
    assert_eq!(latest_started_pid(&daemon.events(&chat.id)), Some(agent));
}

/// The next hub can't tell whether the last one ran it, so the agent hears that it might have. The desktop finishes
/// what it had started.
#[test]
fn a_command_running_as_the_hub_goes_finishes_and_the_next_hub_is_never_asked_to_run_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let home = tempfile::tempdir().unwrap();
    let (_, chat) = daemon.workspace(&client);
    let _desk = Desk::local(&daemon, home.path());
    let (turn, found) = listing(&daemon, &client, &chat.id, 0, true);
    let script = "echo ran >> times; until [ -e go ]; do sleep 0.05; done; touch finished";
    std::fs::write(home.path().join("work.sh"), script).unwrap();
    let asked = json!({"computer":found.unwrap().0, "command":"sh work.sh", "reason":"Check the tide"});
    calls::ask_computer(&daemon, &client, &chat.id, &format!("mcp:roundhouse/run_on_computer {asked}"), turn + 1);
    calls::answer_computer(&daemon, &client, &chat.id, Answer::CommandsForChat);
    wait_until("the chat to say it runs", || {
        daemon.events(&chat.id).iter().any(|event| matches!(event.body, EventBody::CommandStarted { .. }))
    });
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let ran = calls::ended(&daemon, &client, &chat.id, turn + 1);
    std::fs::write(home.path().join("go"), "").unwrap();
    wait_until("the command to finish", || home.path().join("finished").exists());

    let [(said, true)] = ran.as_slice() else { panic!("one call that failed: {ran:?}") };
    assert!(said.contains("the hub may already have done that"), "{said}");
    let ends = daemon
        .events(&chat.id)
        .into_iter()
        .filter_map(|event| if let EventBody::CommandEnded { end, .. } = event.body { Some(end) } else { None });
    assert_eq!(ends.collect::<Vec<_>>(), [CommandEnd::Lost { started: true }], "what the chat says of it");
    assert_eq!(std::fs::read_to_string(home.path().join("times")).unwrap(), "ran\n");
}
