//! What a worker says it holds of its agents' lines.

use protocol::capability::Control;
use protocol::model::Seq;
use protocol::worker::AgentControl;

use super::*;

/// So a hub that connects to it again carries on with their sessions rather than taking them for stopped.
#[tokio::test]
async fn a_worker_lists_the_agents_it_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir.path(), Some(waiting_cli(dir.path()))));
    let mut frames = BufReader::new(hub_read).lines();
    let start = WorkerRequest::AgentStart(AgentSpec { run: RunId::new(4), ..agent_start("s", dir.path(), None) });

    let mut answered = Vec::new();
    // One at a time, since each request runs on a task of its own.
    for (id, request) in [hello(), start, WorkerRequest::RunningAgents].into_iter().enumerate() {
        let id = id as u64;
        hub_write.write_all(&frame::encode(&WorkerCall { id, request }).unwrap()).await.unwrap();
        answered.push(reply(&mut frames, id).await);
    }

    assert!(matches!(answered[1], WorkerOutcome::Response(WorkerResponse::AgentStarted(_))), "{answered:?}");
    let capabilities = Box::new(agents::claude::description().capabilities);
    let agent = protocol::worker::RunningAgent {
        session_id: "s".into(),
        run: RunId::new(4),
        capabilities,
        unread: Some(Vec::new()),
        approvals: Some(Vec::new()),
    };
    assert_eq!(
        answered[2],
        WorkerOutcome::Response(WorkerResponse::RunningAgents(RunningAgentsReply { agents: vec![agent] }))
    );
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker to stop its agent and exit").unwrap();
}

/// What the agent was handed and hasn't taken is what a hub that connects again is told the worker holds, so it sends
/// the rest of the line and not that again.
#[tokio::test]
async fn a_worker_says_which_prompts_its_agent_was_handed_and_hasnt_taken() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir.path(), Some(waiting_cli(dir.path()))));
    let mut frames = BufReader::new(hub_read).lines();
    let start = WorkerRequest::AgentStart(AgentSpec { run: RunId::new(4), ..agent_start("s", dir.path(), None) });
    let handed = |seq: u64| {
        let control = Control::Prompt {
            seq: Seq::new(seq),
            prompt: protocol::prompt::Prompt::new("hello"),
            extras: protocol::capability::prompts::Extras::default(),
        };
        WorkerRequest::AgentControl(AgentControl { session_id: "s".into(), control })
    };

    let mut answered = Vec::new();
    for (id, request) in [hello(), start, handed(3), handed(5), WorkerRequest::RunningAgents].into_iter().enumerate() {
        let id = id as u64;
        hub_write.write_all(&frame::encode(&WorkerCall { id, request }).unwrap()).await.unwrap();
        answered.push(reply(&mut frames, id).await);
    }

    let WorkerOutcome::Response(WorkerResponse::RunningAgents(listed)) = &answered[4] else { panic!("{answered:?}") };
    assert_eq!(listed.agents[0].unread, Some(vec![Seq::new(3), Seq::new(5)]), "{answered:?}");
    hub_write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.expect("the worker to stop its agent and exit").unwrap();
}
