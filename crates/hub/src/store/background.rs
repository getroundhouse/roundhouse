use protocol::client::background::BackgroundWork;
use protocol::event::AgentTask;
use protocol::model::ChatId;
use rusqlite::OptionalExtension as _;

use super::follows::open_for_chat_on;
use super::{OneValue, Scan, Store, StoreError, required_json_at};

impl Store {
    pub(crate) fn background(&self, scan: &Scan, id: &ChatId) -> Result<BackgroundWork, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let mut tasks: Vec<AgentTask> = tx
            .prepare_cached(
                "SELECT CASE WHEN execution IS NULL THEN '[]' ELSE json_extract(execution, '$.tasks') END FROM chats
                 LEFT JOIN scheduled_sessions ON session_id = id WHERE id = ?",
            )?
            .query_row([id.as_str()], |row| required_json_at(row, OneValue))
            .optional()?
            .ok_or(StoreError::ChatGone)?;
        scan.check()?;
        // A reader can join long after the worker listed these commands. Count the time since the hub
        // recorded that list. The next list can be in the log before it replaces the execution's tasks.
        if tasks.iter().any(|task| task.inferred_command.is_some()) {
            let listed = tx
                .prepare_cached(
                    "SELECT ts_ms FROM (
                        SELECT ts_ms, body FROM events INDEXED BY events_by_kind
                        WHERE session_id = ?1 AND kind = 'agent_tasks' ORDER BY seq DESC LIMIT 1
                    ) WHERE json_extract(body, '$.tasks') = ?2",
                )?
                .query_row([id.as_str(), &serde_json::to_string(&tasks)?], OneValue::read::<i64>)
                .optional()?;
            if let Some(at) = listed {
                let since = u64::try_from(self.clock().now_ms().saturating_sub(at)).unwrap_or_default();
                for command in tasks.iter_mut().filter_map(|task| task.inferred_command.as_mut()) {
                    command.elapsed_ms = command.elapsed_ms.saturating_add(since);
                }
            }
        }
        let follows = open_for_chat_on(&tx, id)?;
        Ok(BackgroundWork { tasks, follows: follows.into_iter().map(Into::into).collect() })
    }
}

#[cfg(test)]
#[test]
fn opening_a_chat_counts_time_since_the_hub_received_the_background_list_once() {
    use protocol::event::{EventBody, InferredCommand, TaskKind};
    use protocol::model::RunId;
    use protocol::worker::executions::{Said, WorkerEvent};

    use super::tests::{store_with_chat, with_scan};
    use crate::clock::Clock;

    let dir = tempfile::tempdir().unwrap();
    let mut store = store_with_chat(dir.path());
    store.clock = Clock::fixed(10_000);
    let mut execution = hub_scheduling::testing::running();
    execution.tasks.push(AgentTask {
        inferred_command: Some(InferredCommand { elapsed_ms: 500 }),
        ..AgentTask::new("build", TaskKind::Command)
    });
    let body = EventBody::AgentTasks { tasks: execution.tasks.clone(), stopped: vec![] };
    let said = Said { body, timing: None, raw: None, files: vec![] };
    store.hears("s", WorkerEvent::Said { run: RunId::new(1), said: Box::new(said) });
    store.hears("s", WorkerEvent::ExecutionChanged(Box::new(execution)));

    let elapsed = || {
        let work = with_scan(|scan| store.background(scan, &"s".into())).unwrap();
        work.tasks[0].inferred_command.unwrap().elapsed_ms
    };
    assert_eq!(elapsed(), 500);
    store.clock.advance(1000);
    assert_eq!(elapsed(), 1500);
    store.clock.advance(1);
    assert_eq!(elapsed(), 1501);
}
