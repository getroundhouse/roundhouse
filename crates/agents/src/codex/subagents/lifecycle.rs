use protocol::capability::calls::call::{Runs, StartSubagent};
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{AgentTask, ContentBlock, EventBody, TaskKind, TaskOutcome};
use protocol::model::{SubagentId, ToolUseId};
use serde_json::Value;

use super::native::{Activity, Kind};
use super::routing::Scope;
use super::tracking::Run;
use crate::AgentError;
use crate::codex::control;
use crate::codex::running::Shared;
use crate::codex::state::{ThreadId, TurnId};

pub(in crate::codex) async fn activity(shared: &Shared, scope: &Scope, activity: Activity, raw: String) {
    match activity.kind {
        Kind::Started => {
            let call = activity.id;
            let details = StartSubagent {
                persona: None,
                description: Some(activity.agent_path),
                prompt: String::new(),
                model: activity.model,
                effort: activity.reasoning_effort,
                runs: Runs::Background,
                resumes: None,
            };
            let subagent = activity.agent_thread_id.subagent();
            {
                let mut state = shared.state.lock();
                if state.subagents.runs.contains_key(&subagent) {
                    return;
                }
                let run = Run {
                    call: call.clone(),
                    parent: scope.parent.clone(),
                    details: details.clone(),
                    turn: None,
                    reply: None,
                    ended: false,
                    answered: false,
                };
                state.subagents.runs.insert(subagent.clone(), run);
            }
            shared
                .run
                .event(
                    EventBody::Assistant {
                        message_id: Some(call.to_string().into()),
                        subagent: scope.parent.clone(),
                        model: None,
                        blocks: vec![ContentBlock::Call { id: call.clone(), call: Call::Subagent(details.clone()) }],
                        first_index: None,
                    },
                    Some(raw),
                )
                .await;
            started(shared, subagent, call, details).await;
        }
        // These describe an operation, not a child's turn, so a late completion can't end a follow-up started since.
        Kind::Interacted | Kind::Interrupted | Kind::Completed | Kind::Unknown => {}
    }
}

/// A new turn on a child that had finished is a follow-up, which starts the same subagent again under the call that
/// first started it.
pub(in crate::codex) async fn turn_started(shared: &Shared, params: &Value) -> Result<(), AgentError> {
    let Some(thread) = params["threadId"].as_str() else { return Ok(()) };
    let subagent = ThreadId(thread.into()).subagent();
    let turn: TurnId = serde_json::from_value(params["turn"]["id"].clone())?;
    let again = {
        let mut state = shared.state.lock();
        let Some(run) = state.subagents.runs.get_mut(&subagent) else { return Ok(()) };
        if run.turn.as_ref() == Some(&turn) {
            return Ok(());
        }
        run.turn = Some(turn);
        let again = std::mem::replace(&mut run.ended, false);
        if again {
            run.reply = None;
        }
        again.then(|| (run.call.clone(), run.details.clone()))
    };
    if let Some((call, details)) = again {
        started(shared, subagent, call, details).await;
    }
    Ok(())
}

async fn started(shared: &Shared, subagent: SubagentId, call: ToolUseId, details: StartSubagent) {
    shared
        .run
        .event(
            EventBody::SubagentStarted {
                subagent: Some(subagent),
                call,
                kind: details.persona.map(|name| name.to_string()),
                description: details.description,
                prompt: (!details.prompt.is_empty()).then_some(details.prompt),
                in_background: true,
            },
            None,
        )
        .await;
    tasks(shared).await;
}

/// Only its first end answers its call, which the chat draws it in. A follow-up's report goes to its record.
pub(in crate::codex) async fn complete(shared: &Shared, subagent: &SubagentId, turn: &Value, raw: String) {
    let ended = {
        let mut state = shared.state.lock();
        let Some(run) = state.subagents.runs.get_mut(subagent) else { return };
        let ending: Option<TurnId> = serde_json::from_value(turn["id"].clone()).ok();
        let another = ending.is_some() && run.turn.is_some() && ending != run.turn;
        if run.ended || another {
            return;
        }
        run.ended = true;
        let answers = !std::mem::replace(&mut run.answered, true);
        (run.call.clone(), run.parent.clone(), run.reply.take(), answers)
    };
    control::settle(shared, Some(subagent)).await;
    let outcome = match turn["status"].as_str() {
        Some("completed") => TaskOutcome::Finished,
        Some("interrupted") => TaskOutcome::Stopped,
        Some("failed") => TaskOutcome::Failed,
        _ => TaskOutcome::Unknown,
    };
    let (call, parent, report, answers) = ended;
    shared
        .run
        .event(
            EventBody::SubagentEnded {
                subagent: subagent.clone(),
                outcome,
                report: report.clone(),
                context_tokens: None,
            },
            Some(raw),
        )
        .await;
    if answers {
        shared
            .run
            .event(
                EventBody::AgentUser {
                    subagent: parent,
                    blocks: vec![ContentBlock::CallResult {
                        tool_use_id: call,
                        output: CallOutput::Report { report: report.unwrap_or_default() },
                        is_error: matches!(outcome, TaskOutcome::Failed),
                        denied: None,
                        images: Vec::new(),
                    }],
                },
                None,
            )
            .await;
    }
    tasks(shared).await;
}

pub(in crate::codex) async fn tasks(shared: &Shared) {
    let (mut tasks, idle) = {
        let state = shared.state.lock();
        let runs = &state.subagents.runs;
        let at_work = |subagent: &SubagentId| runs.get(subagent).is_some_and(|run| !run.ended);
        let tasks: Vec<_> = runs
            .iter()
            .filter(|(_, run)| !run.ended)
            .map(|(subagent, run)| AgentTask {
                description: run.details.description.clone(),
                call: Some(run.call.clone()),
                subagent: Some(subagent.clone()),
                part_of: run.parent.clone().filter(at_work),
                ..AgentTask::new(run.call.to_string(), TaskKind::Subagent)
            })
            .collect();
        let idle = state.turn.is_none();
        (tasks, idle)
    };
    tasks.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    shared.run.event(EventBody::AgentTasks { tasks, stopped: Vec::new() }, None).await;
    if idle {
        control::report_state(shared).await;
    }
}
