use protocol::client::reader::Body;
use protocol::event::EventBody;

use super::command;

#[expect(clippy::too_many_lines, reason = "One arm per recorded event, omitting non-transcript fields")]
pub(super) fn body(event: &EventBody, member: usize) -> Body {
    match event {
        EventBody::ChatTitleChecked(check) => Body::ChatTitleChecked(check.clone()),
        EventBody::WorkspaceTitleChecked(check) => Body::WorkspaceTitleChecked(check.clone()),
        EventBody::Diagnostic { fact } => Body::Diagnostic { fact: fact.clone() },
        EventBody::UserPrompt { client_msg_id, prompt, from } => {
            Body::UserPrompt { client_msg_id: client_msg_id.clone(), prompt: prompt.clone(), from: from.clone() }
        }
        EventBody::PromptTaken { prompt } => Body::PromptTaken { prompt: *prompt },
        EventBody::PromptDropped { prompt } => Body::PromptDropped { prompt: *prompt },
        EventBody::PromptUnconfirmed { prompt, withdrawn } => {
            Body::PromptUnconfirmed { prompt: *prompt, withdrawn: *withdrawn }
        }
        EventBody::AgentChanged { from, to, from_name, to_name, history } => Body::AgentChanged {
            from: *from,
            to: *to,
            from_name: from_name.clone(),
            to_name: to_name.clone(),
            history: *history,
        },
        EventBody::AgentStarted { pid, resumed, build, previous_build, login, capabilities } => Body::AgentStarted {
            pid: *pid,
            resumed: *resumed,
            build: build.clone(),
            previous_build: previous_build.clone(),
            login: *login,
            capabilities: capabilities.clone(),
        },
        EventBody::AgentInit { launch_only, recovered, mode, .. } => {
            Body::AgentInit { launch_only: *launch_only, recovered: *recovered, mode: *mode }
        }
        EventBody::AgentState { state } => Body::AgentState { state: *state },
        EventBody::AgentTasks { tasks, stopped } => Body::AgentTasks { tasks: tasks.clone(), stopped: stopped.clone() },
        EventBody::TaskChanged { task, change, call, outcome } => {
            Body::TaskChanged { task: task.clone(), change: *change, call: call.clone(), outcome: *outcome }
        }
        EventBody::OwnTurn(value) => Body::OwnTurn(value.clone()),

        EventBody::SubagentStarted { call, subagent, kind, description, prompt, in_background } => {
            Body::SubagentStarted {
                call: call.clone(),
                subagent: subagent.clone(),
                kind: kind.clone(),
                description: description.clone(),
                prompt: prompt.clone(),
                in_background: *in_background,
            }
        }
        EventBody::SubagentContext { subagent, tokens } => {
            Body::SubagentContext { subagent: subagent.clone(), tokens: *tokens }
        }
        EventBody::SubagentEnded { subagent, outcome, report, context_tokens } => Body::SubagentEnded {
            subagent: subagent.clone(),
            outcome: *outcome,
            report: report.clone(),
            context_tokens: *context_tokens,
        },
        EventBody::Assistant { message_id, model, blocks, first_index, .. } => Body::Assistant {
            message_id: message_id.clone(),
            model: model.clone(),
            first_index: *first_index,
            block: blocks.get(member).cloned(),
        },
        EventBody::AgentUser { blocks, .. } => Body::AgentUser { block: blocks.get(member).cloned() },
        EventBody::ToolCallDropped { tool_use_id } => Body::ToolCallDropped { tool_use_id: tool_use_id.clone() },
        EventBody::ModelRerouted(value) => Body::ModelRerouted(value.clone()),
        EventBody::QuestionAsked { question_id, questions, reply, withdrawn } => Body::QuestionAsked {
            question_id: question_id.clone(),
            questions: questions.clone(),
            reply: reply.clone(),
            withdrawn: withdrawn.clone(),
        },
        EventBody::QuestionWithdrawn { question_id, asked, why } => {
            Body::QuestionWithdrawn { question_id: question_id.clone(), asked: *asked, why: why.clone() }
        }
        EventBody::GoalBlocked { goal, resolution } => {
            Body::GoalBlocked { goal: goal.clone(), resolution: *resolution }
        }
        EventBody::GoalResolved { blocked, resolution } => {
            Body::GoalResolved { blocked: *blocked, resolution: *resolution }
        }
        EventBody::GoalMet(value) => Body::GoalMet(value.clone()),
        EventBody::TurnEnded {
            outcome,
            errors,
            duration_ms,
            cost_usd,
            num_turns,
            started_at_ms,
            models,
            tokens,
            reroutes,
            only_compacted,
            request_failed,
            result,
            reply,
        } => Body::TurnEnded {
            outcome: *outcome,
            errors: errors.clone(),
            duration_ms: *duration_ms,
            cost_usd: *cost_usd,
            num_turns: *num_turns,
            started_at_ms: *started_at_ms,
            models: models.clone(),
            tokens: *tokens,
            reroutes: reroutes.clone(),
            only_compacted: *only_compacted,
            request_failed: *request_failed,
            result: result.clone(),
            reply: reply.clone(),
        },
        EventBody::RequestFailed { failure, again, tries, .. } => {
            Body::RequestFailed { failure: failure.clone(), again: *again, tries: tries.clone() }
        }
        EventBody::CommandAsked { id, on, command } => command::asked(id, on, command),
        EventBody::ApprovalRequested { approval_id, request, about, asked_by } => Body::ApprovalRequested {
            approval_id: approval_id.clone(),
            request: request.clone(),
            tool_use_id: about.tool_use_id().cloned(),
            asked_by: asked_by.clone(),
        },
        EventBody::ApprovalResolved { approval_id, decision, by_setting } => Body::ApprovalResolved {
            approval_id: approval_id.clone(),
            decision: decision.clone(),
            by_setting: *by_setting,
        },
        EventBody::AgentExited { reason, code, signal, stderr_tail } => {
            Body::AgentExited { reason: *reason, code: *code, signal: *signal, stderr_tail: stderr_tail.clone() }
        }
        EventBody::Notice { level, message, .. } => Body::Notice { level: *level, message: message.clone() },
        EventBody::AgentMode { mode, from } => Body::AgentMode { mode: *mode, from: *from },

        EventBody::AgentCompacting { written_chars } => Body::AgentCompacting { written_chars: *written_chars },
        EventBody::CompactionAsked { client_msg_id, keeping } => {
            Body::CompactionAsked { client_msg_id: client_msg_id.clone(), keeping: keeping.clone() }
        }
        EventBody::AgentCompacted { asked, keeping, outcome } => {
            Body::AgentCompacted { asked: *asked, keeping: keeping.clone(), outcome: outcome.clone() }
        }
        EventBody::CacheExpired { idle_ms, read_tokens, written_tokens } => {
            Body::CacheExpired { idle_ms: *idle_ms, read_tokens: *read_tokens, written_tokens: *written_tokens }
        }
        EventBody::ConversationStarted { device } => Body::ConversationStarted { device: device.clone() },
        // A command's own item says its start and its end.
        EventBody::CommandStarted { .. }
        | EventBody::CommandEnded { .. }
        | EventBody::AgentLimits { .. }
        | EventBody::AgentOther { .. }
        | EventBody::Unknown => Body::Unknown,
    }
}
