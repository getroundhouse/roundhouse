use protocol::event::{AgentTask, EventBody, TaskKind};
use protocol::model::{SessionId, SessionStatus, ToolUseId};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::stand_in_workers::{a_chat, a_turn, hub_with_stand_in_workers, the_agent_says};

fn task(id: &str, kind: TaskKind, call: Option<&str>) -> AgentTask {
    AgentTask { call: call.map(ToolUseId::from), ..AgentTask::new(id, kind) }
}

fn listed(tasks: Vec<AgentTask>) -> EventBody {
    EventBody::AgentTasks { tasks, stopped: Vec::new() }
}

async fn recorded(hub: &Hub, chat: &SessionId) -> (Vec<(String, TaskKind, Option<String>)>, SessionStatus) {
    let session = hub.session_get(chat.clone()).await.unwrap();
    let tasks = session.background_tasks.into_iter();
    let each = tasks.map(|task| (task.id.to_string(), task.kind, task.call.map(|call| call.to_string()))).collect();
    (each, session.status)
}

/// The agent says what a task is only a line after it first lists it, so it lists the same tasks again.
#[tokio::test]
async fn the_record_takes_each_list_whole_though_only_what_a_task_is_has_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("watch the suite"), None).await;
    let (command, monitor, subagent) = (TaskKind::Command, TaskKind::Monitor, TaskKind::Subagent);
    let suite = || task("suite", command, Some("c1"));
    let says = |tasks| the_agent_says(&hub, &asked, &chat.id, [listed(tasks)]);

    says(vec![suite(), task("watch", command, None)]).await;
    let first = recorded(&hub, &chat.id).await;
    says(vec![suite(), task("watch", monitor, Some("c2"))]).await;
    let a_monitor = recorded(&hub, &chat.id).await;
    says(vec![suite(), task("watch", monitor, Some("c2")), task("look", subagent, None)]).await;
    says(vec![suite(), task("watch", monitor, Some("c2")), task("look", subagent, Some("c3"))]).await;
    let its_call = recorded(&hub, &chat.id).await;
    says(Vec::new()).await;

    let (background, named) = (SessionStatus::Background, |call: &str| Some(call.to_string()));
    let (suite, watch) = (("suite".to_string(), command, named("c1")), ("watch".to_string(), monitor, named("c2")));
    assert_eq!(first, (vec![suite.clone(), ("watch".into(), command, None)], background), "as it was first listed");
    assert_eq!(a_monitor, (vec![suite.clone(), watch.clone()], background), "a monitor's, once the agent said so");
    let look = ("look".to_string(), subagent, named("c3"));
    assert_eq!(its_call, (vec![suite, watch, look], background), "with the call that started the subagent");
    assert_eq!(recorded(&hub, &chat.id).await.0, [], "none, once the agent lists none");
}
