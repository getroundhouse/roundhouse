use protocol::capability::Report;
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use serde::Deserialize;
use serde_json::Value;

use super::running::Shared;
use super::subagents::Scope;
use crate::{AgentError, AgentOutput};

/// A subagent's thread has its own turns, whose plan says nothing of the agent's.
pub(super) async fn plan(shared: &Shared, params: &Value, scope: &Scope) -> Result<(), AgentError> {
    if scope.parent.is_some() {
        return Ok(());
    }
    let Plan { explanation, plan } = Plan::deserialize(params)?;
    let items = plan.into_iter().map(todo).collect();
    shared.run.emit(AgentOutput::Report(Report::Todos(TodoList { items, note: explanation }))).await;
    Ok(())
}

#[derive(Deserialize)]
struct Plan {
    explanation: Option<String>,
    plan: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    step: String,
    status: StepStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum StepStatus {
    Pending,
    InProgress,
    Completed,
    #[serde(other)]
    Unknown,
}

fn todo(Step { step, status }: Step) -> Todo {
    let status = match status {
        StepStatus::Pending => TodoStatus::Pending,
        StepStatus::InProgress => TodoStatus::InProgress,
        StepStatus::Completed => TodoStatus::Done,
        StepStatus::Unknown => TodoStatus::Unknown,
    };
    Todo { id: None, text: step, status, doing: None, priority: None, after: Vec::new() }
}
