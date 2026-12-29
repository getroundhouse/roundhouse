use super::{Body, Document, Item};
use crate::event::{About, EventBody, SessionEvent};

impl Item {
    pub fn event(&self, document: &Document) -> SessionEvent {
        SessionEvent {
            session_id: document.chat.clone(),
            seq: self.order.id.seq,
            ts_ms: self.recorded_at_ms,
            timing: self.timing,
            run: self.run,
            subagent: document.child.clone(),
            place: self.place,
            interaction: self.interaction,
            answered_by: self.agent,
            body: self.project(document),
            raw: None,
        }
    }

    #[expect(clippy::too_many_lines, reason = "One projection per transcript fact")]
    fn project(&self, document: &Document) -> EventBody {
        match self.body.clone() {
            Body::UserPrompt { client_msg_id, prompt, from } => EventBody::UserPrompt { client_msg_id, prompt, from },
            Body::PromptTaken { prompt } => EventBody::PromptTaken { prompt },
            Body::PromptDropped { prompt } => EventBody::PromptDropped { prompt },
            Body::PromptUnconfirmed { prompt, withdrawn } => EventBody::PromptUnconfirmed { prompt, withdrawn },
            Body::AgentChanged { from, to, from_name, to_name, history } => {
                EventBody::AgentChanged { from, to, from_name, to_name, history }
            }
            Body::AgentStarted { pid, resumed, build, previous_build, login, capabilities } => {
                EventBody::AgentStarted { pid, resumed, build, previous_build, login, capabilities }
            }
            Body::TaskChanged { task, change, call, outcome } => EventBody::TaskChanged { task, change, call, outcome },
            Body::OwnTurn(value) => EventBody::OwnTurn(value),
            Body::SubagentStarted { call, subagent, kind, description, prompt, in_background } => {
                EventBody::SubagentStarted { call, subagent, kind, description, prompt, in_background }
            }
            Body::SubagentContext { subagent, tokens } => EventBody::SubagentContext { subagent, tokens },
            Body::SubagentEnded { subagent, outcome, report, context_tokens } => {
                EventBody::SubagentEnded { subagent, outcome, report, context_tokens }
            }
            Body::Assistant { message_id, model, first_index, block } => EventBody::Assistant {
                message_id,
                model,
                first_index: first_index.and_then(|index| index.checked_add(self.order.id.member)),
                blocks: block.into_iter().collect(),
                subagent: document.child.clone(),
            },
            Body::AgentUser { block } => {
                EventBody::AgentUser { blocks: block.into_iter().collect(), subagent: document.child.clone() }
            }
            Body::ToolCallDropped { tool_use_id } => EventBody::ToolCallDropped { tool_use_id },
            Body::ModelRerouted(value) => EventBody::ModelRerouted(value),
            Body::QuestionAsked { question_id, questions, reply, withdrawn } => {
                EventBody::QuestionAsked { question_id, questions, reply, withdrawn }
            }
            Body::QuestionWithdrawn { question_id, asked, why } => {
                EventBody::QuestionWithdrawn { question_id, asked, why }
            }
            Body::GoalBlocked { goal, resolution } => EventBody::GoalBlocked { goal, resolution },
            Body::GoalResolved { blocked, resolution } => EventBody::GoalResolved { blocked, resolution },
            Body::GoalMet(value) => EventBody::GoalMet(value),
            Body::TurnEnded {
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
            } => EventBody::TurnEnded {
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
            },
            Body::RequestFailed { failure, again, tries } => {
                EventBody::RequestFailed { failure, again, tries, subagent: document.child.clone() }
            }
            Body::Command(command) => {
                EventBody::CommandAsked { id: command.id, on: command.on, command: command.command }
            }
            Body::ApprovalRequested { approval_id, request, tool_use_id, asked_by } => {
                EventBody::ApprovalRequested { approval_id, request, about: About::call(tool_use_id), asked_by }
            }
            Body::ApprovalResolved { approval_id, decision, by_setting } => {
                EventBody::ApprovalResolved { approval_id, decision, by_setting }
            }
            Body::AgentExited { reason, code, signal, stderr_tail } => {
                EventBody::AgentExited { reason, code, signal, stderr_tail }
            }
            Body::Notice { level, message } => EventBody::Notice { level, message, subagent: document.child.clone() },
            Body::AgentMode { mode, from } => EventBody::AgentMode { mode, from },
            Body::AgentCompacting { written_chars } => EventBody::AgentCompacting { written_chars },
            Body::CompactionAsked { client_msg_id, keeping } => EventBody::CompactionAsked { client_msg_id, keeping },
            Body::AgentCompacted { asked, keeping, outcome } => EventBody::AgentCompacted { asked, keeping, outcome },
            Body::CacheExpired { idle_ms, read_tokens, written_tokens } => {
                EventBody::CacheExpired { idle_ms, read_tokens, written_tokens }
            }
            Body::ConversationStarted { device } => EventBody::ConversationStarted { device },
            Body::ChatTitleChecked(check) => EventBody::ChatTitleChecked(check),
            Body::WorkspaceTitleChecked(check) => EventBody::WorkspaceTitleChecked(check),
            Body::Diagnostic { fact } => EventBody::Diagnostic { fact },
            Body::AgentState { state } => EventBody::AgentState { state },
            Body::AgentInit { launch_only, recovered, mode } => EventBody::AgentInit {
                launch_only,
                recovered,
                mode,
                agent_session_id: None,
                model: None,
                cwd: None,
                agent_version: None,
            },
            Body::AgentTasks { tasks, stopped } => EventBody::AgentTasks { tasks, stopped },
            Body::Unknown => EventBody::Unknown,
        }
    }
}
