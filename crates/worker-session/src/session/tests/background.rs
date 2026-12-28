#![cfg(test)]

use agents::{Activity, AgentOutput};
use protocol::event::{AgentTask, EventBody, TaskKind};

use super::cancelling::SlowChat;

fn lists(tasks: Vec<AgentTask>, stopped: &[&str]) -> AgentOutput {
    let stopped = stopped.iter().map(|&id| id.into()).collect();
    AgentOutput::event(EventBody::AgentTasks { tasks, stopped }, None)
}

/// An agent usually goes on by itself once its work is done. Nothing waits for one that doesn't.
#[tokio::test]
async fn background_work_ending_leaves_the_chat_idle_with_nothing_more_from_the_agent() {
    let SlowChat { mut chat, output, .. } = SlowChat::idle(Ok(())).await;

    output.send(lists(vec![AgentTask::new("server", TaskKind::Command)], &[])).await.unwrap();
    chat.until("idle, ready, run 1, 1 in the background").await;

    output.send(lists(Vec::new(), &[])).await.unwrap();
    chat.until("idle, ready, run 1").await;
}

/// On SIGTERM, Claude Code stops its tasks and lists none left before it exits.
#[tokio::test]
async fn an_exit_says_when_the_agent_stopped_its_background_work_on_the_way_out() {
    for (kind, stopped, goes_on, exited) in [
        (TaskKind::Command, &["task"][..], false, "run 1 exited, its work stopped"),
        (TaskKind::Command, &[], false, "run 1 exited"),
        (TaskKind::Wait, &["task"], false, "run 1 exited"),
        (TaskKind::Command, &["task"], true, "run 1 exited"),
    ] {
        let mut slow = SlowChat::idle(Ok(())).await;
        slow.output.send(lists(vec![AgentTask::new("task", kind)], &[])).await.unwrap();
        slow.output.send(lists(Vec::new(), stopped)).await.unwrap();
        if goes_on {
            slow.is_doing(Activity::Running(None)).await;
            slow.is_doing(Activity::Idle).await;
        }
        let exit = AgentOutput::Exited { code: Some(143), signal: None, stderr_tail: vec![], requested: false };
        slow.output.send(exit).await.unwrap();

        let read = slow.chat.until("idle, ready").await;
        assert!(read.contains(&exited.to_owned()), "{kind:?}, {stopped:?}, {goes_on}: {read:?}");
    }
}
