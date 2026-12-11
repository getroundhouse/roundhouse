#![cfg(test)]

use std::path::PathBuf;
use std::process::Command;

use protocol::event::EventBody;
use protocol::model::{Seq, WorkspaceStatus};

use crate::support::{Gate, TestDaemon, assert_gapless, assistant_text, git, read_all, wait_for_turn_end, wait_until};

#[test]
fn a_session_runs_in_a_real_worktree_with_the_worker_as_a_separate_process() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    assert_eq!(git(&worktree, &["branch", "--show-current"]), workspace.branch.as_str());
    assert_eq!(
        workspace.branch.as_str(),
        format!("{}/start", workspace.name),
        "its branches go in a folder of its name"
    );
    assert_eq!(workspace.status, WorkspaceStatus::Ready);

    client.session_prompt(&session.id, "say:hello from the agent; tool:pwd && echo made > made.txt", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_gapless(&events);
    assert_eq!(assistant_text(&events), "hello from the agent");

    assert!(worktree.join("made.txt").exists());
    assert!(!daemon.repo().join("made.txt").exists());
    let reported = events.iter().find_map(|e| match &e.body {
        EventBody::AgentInit { cwd, .. } => cwd.clone(),
        _ => None,
    });
    assert_eq!(reported.map(|c| PathBuf::from(c).canonicalize().unwrap()), Some(worktree.canonicalize().unwrap()));

    // hub, worker and agent, each its own process, and the worker in its own process group, apart from the hub's, so it
    // can outlive the hub.
    let agent_pid = events.iter().find_map(|e| match &e.body {
        EventBody::AgentStarted { pid, .. } => Some(*pid),
        _ => None,
    });
    let agent_pid = agent_pid.expect("an AgentStarted event");
    let asked = |what: &str, pid: u32| -> u32 {
        let out = Command::new("ps").args(["-o", &format!("{what}="), "-p", &pid.to_string()]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
    };
    let worker_pid = asked("ppid", agent_pid);
    assert_ne!(worker_pid, daemon.hub_pid());
    assert_eq!(asked("pgid", worker_pid), worker_pid);
}

#[test]
fn a_prompt_sent_mid_turn_folds_in_and_the_session_stays_running_until_it_is_done() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let first = Gate::new(&daemon, "first");
    client.session_prompt(&session.id, &format!("slow-until:{first}:first"), None).unwrap();
    wait_until("the first turn to start", || {
        read_all(&client, &session.id).iter().any(|e| matches!(e.body, EventBody::AgentInit { .. }))
    });
    client.session_prompt(&session.id, "say:second", None).unwrap();
    first.open_once_the_agent_has_a_prompt();

    let events = wait_for_turn_end(&client, &session.id, 1);
    let text = assistant_text(&events);
    assert!(text.ends_with("second"), "{text}");
    let ended = events.iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count();
    assert_eq!(ended, 1, "a folded prompt shares the turn's result");
}

#[test]
fn many_sessions_run_at_once_without_mixing_their_output() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let gates = Vec::from_fn(4, |i| Gate::new(&daemon, &format!("streaming-{i}")));
    let sessions = Vec::from_fn(4, |i| {
        let (workspace, session) = daemon.workspace(&client);
        client.session_prompt(&session.id, &format!("slow-until:{}:s{i}-; tool:pwd", gates[i]), None).unwrap();
        (workspace, session, format!("s{i}-"))
    });

    wait_until("every agent to stream", || gates.iter().all(|gate| gate.said() > 0));
    for gate in &gates {
        gate.open();
    }

    for (_, session, marker) in &sessions {
        let events = wait_for_turn_end(&client, &session.id, 1);
        assert_gapless(&events);
        let text = assistant_text(&events);
        assert!(text.contains(marker.as_str()), "{text}");
        for (_, _, other) in &sessions {
            assert!(other == marker || !text.contains(other.as_str()), "{text}");
        }
    }
    assert_eq!(client.hub_status().unwrap().workers, 4);
}

#[test]
fn raw_agent_lines_are_kept_so_the_log_can_be_rebuilt() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let (events, _) = client.session_read(&session.id, Seq::new(1), 100, true).unwrap();
    let assistant = events.iter().find(|e| matches!(e.body, EventBody::Assistant { .. })).unwrap();
    let raw: serde_json::Value = serde_json::from_str(assistant.raw.as_ref().unwrap()).unwrap();
    assert_eq!(raw["message"]["content"][0]["text"], "hello");
    // The prompt was the hub's own record, so it has no raw line.
    assert!(events[0].raw.is_none());
}
