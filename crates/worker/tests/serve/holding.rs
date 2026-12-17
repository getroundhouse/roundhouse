use protocol::capability::Control;
use protocol::model::Seq;
use protocol::worker::AgentControl;

use super::*;

#[tokio::test]
async fn a_worker_lists_the_agents_it_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir.path(), Some(waiting_cli(dir.path()))));
    let mut frames = BufReader::new(hub_read).lines();
    let start = WorkerRequest::AgentStart(AgentSpec { run: RunId::new(4), ..agent_start("s", dir.path(), None) });

    let mut answered = Vec::new();
    // One at a time, since each request runs on its own task.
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

#[tokio::test]
async fn recovering_history_while_claude_is_still_starting_asks_for_this_run_and_seeds_the_replacement() {
    use protocol::capability::conversation::{HistoryItem, Start};
    use protocol::worker::{RecentHistory, RecoverHistory};

    let dir = tempfile::tempdir().unwrap();
    let program = cli(
        dir.path(),
        r#"
read -r init
case " $* " in
    *" --resume missing "*) echo "No conversation found with session ID: missing" >&2; exit 1;;
    *" --fork-session "*) ;;
    *) exit 2;;
esac
while [ "$#" -gt 0 ] && [ "$1" != --resume ]; do shift; done
cat "$2" > history
printf '{"type":"control_response","response":{"request_id":"roundhouse-login-initialize","subtype":"success"}}\n'
exec sleep 100"#,
    );
    let Worker { read, mut write, running } = start_worker(config(dir.path(), Some(program)));
    let mut frames = BufReader::new(read).lines();
    send(&mut write, [hello(), WorkerRequest::ServeTools(ServeTools { port: None })]).await;
    assert!(matches!(reply(&mut frames, 1).await, WorkerOutcome::Response(WorkerResponse::ToolsServing(_))));
    let mut spec = agent_start("chat", dir.path(), Some(ToolsToken::new("token")));
    let run = RunId::new(42);
    spec.run = run;
    spec.chat_questions = true;
    spec.start = Start::Resume { conversation: "missing".into() };
    let request = WorkerRequest::AgentStart(spec);
    write.write_all(&frame::encode(&WorkerCall { id: 2, request }).unwrap()).await.unwrap();
    let items = vec![HistoryItem::User { text: "earlier".into() }];
    let answer = AskReply::RecentHistory(RecentHistory { items });
    let asked = hub_answers(&mut frames, &mut write, answer).await;
    assert_eq!(asked, ("chat".into(), WorkerAsk::RecoverHistory(RecoverHistory { run })));
    let launched = reply(&mut frames, 2).await;
    assert!(matches!(launched, WorkerOutcome::Response(WorkerResponse::AgentStarted(_))), "{launched:?}");
    let seed = std::fs::read(dir.path().join("history")).unwrap();
    let row: Value = serde_json::from_slice(&seed).unwrap();
    assert_eq!(row["message"]["content"][0]["text"], "earlier");
    write.shutdown().await.unwrap();
    timeout(Duration::from_secs(10), running).await.unwrap().unwrap();
}
