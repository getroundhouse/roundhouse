use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::{calls::Call, settings, turns::OwnTurn};
use protocol::event::{AgentTask, EndedTask, TaskKind, TaskOutcome, TokenUsage};
use protocol::model::{AgentSessionId, ApprovalId, ModelName, Seq, TaskId, ToolUseId};
use serde_json::Value;

use super::wakeup::IdleOwnTurn;
use crate::acp::{ConfigOption, FieldSpec, PermissionRequest, ToolCallWire};

#[derive(Clone, Debug)]
pub(super) struct TranscriptCursor {
    pub(super) path: PathBuf,
    /// Byte offset through which `wakeup::watch` ignores historical and in-turn steps.
    pub(super) wakeup_floor: u64,
}

impl TranscriptCursor {
    pub(super) fn new(path: PathBuf, offset: u64) -> Self {
        Self { path, wakeup_floor: offset }
    }

    pub(super) fn advance(&mut self, offset: u64) {
        self.wakeup_floor = self.wakeup_floor.max(offset);
    }
}

#[derive(Clone, Debug)]
pub(super) struct PlanArtifact {
    pub(super) path: PathBuf,
    pub(super) written_content: Option<String>,
}

pub(super) struct Conversation {
    pub(super) session_id: Option<AgentSessionId>,
    /// `agy`'s trajectory log for this conversation and the byte offset already passed.
    pub(super) transcript: Option<TranscriptCursor>,
    /// `agy`'s artifact directory (`brain/<sessionId>`) for this conversation.
    pub(super) brain_dir: Option<PathBuf>,
    /// A plan artifact written or edited during the current `Plan` turn (such as `brain/<sessionId>/plan.md`).
    pub(super) plan_artifact: Option<PlanArtifact>,
    pub(super) model: ModelName,
    /// The mode the session is set to; when changed mid-turn, takes effect once idle on the next child launch.
    pub(super) mode: ApprovalMode,
    /// The mode the currently running `agy acp` child process was launched for.
    pub(super) process_mode: ApprovalMode,
    pub(super) effort: settings::Effort,
    pub(super) hold_plans: bool,
    pub(super) config_options: Vec<ConfigOption>,
    /// Ordered `session/prompt` RPCs still awaiting their JSON-RPC completion. A mid-turn steer appends a second entry;
    /// `agy` resolves the superseded RPC first with `stopReason: "end_turn"` and keeps the turn open under the newer ID.
    pub(super) prompts: VecDeque<InFlightPrompt>,
    pub(super) idle_own_turn: IdleOwnTurn,
    pub(super) ending: Ending,
    pub(super) cancelling: bool,
    /// What the turn's earlier prompts took, since `agy` reports each `session/prompt`'s own: a plan's, which its
    /// approval or feedback carries on in a prompt of its own. A steer's superseded prompt reports nothing, since the
    /// steering one reports the whole turn's, as `docs/reference/antigravity-cli.md` says.
    pub(super) earlier_tokens: Option<TokenUsage>,
    pub(super) streaming_thought: Option<(String, String)>,
    pub(super) streaming_text: Option<(String, String)>,
    pub(super) reply: Option<String>,
    pub(super) next_message: u64,
    pub(super) next_call_order: u64,
    /// Open calls emitted as `ContentBlock::Call` and not yet settled by `CallResult` or `ToolCallDropped`.
    pub(super) calls: HashMap<ToolUseId, OpenCall>,
    /// Every call ID already emitted as `ContentBlock::Call` in this run, so repeated `tool_call` / `tool_call_update`
    /// notifications for the same tool call never emit a second `Call` block.
    pub(super) emitted_calls: HashSet<ToolUseId>,
    pub(super) denied_calls: HashSet<ToolUseId>,
    pub(super) listed_tasks: Vec<AgentTask>,
    pub(super) ended_tasks: Vec<EndedTask>,
    pub(super) waiting: HashMap<ApprovalId, Waiting>,
}

pub(super) struct OpenCall {
    pub(super) call: Call,
    pub(super) order: u64,
    /// Whether `agy` can keep this call running in the background after the current `session/prompt` finishes.
    pub(super) outlives_turn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    /// It hasn't begun to, or there's no turn.
    Not,
    /// Its last prompt has finished, and its end, or its plan, is being recorded.
    Recording,
    /// Its end waits on the person's decision on its plan.
    HeldForPlan,
}

#[derive(Clone, Debug)]
pub(super) struct InFlightPrompt {
    pub(super) rpc_id: u64,
    pub(super) origin: PromptOrigin,
    pub(super) taken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromptOrigin {
    /// A user prompt (`Some(seq)`) or an internal continuation such as plan approval (`None`).
    Prompt(Option<Seq>),
    /// An on-demand `/compact` `session/prompt` answering `CompactionAsked` at `asked`.
    Compact { asked: Seq, started_at: Instant },
}

impl InFlightPrompt {
    pub(super) fn seq(&self) -> Option<Seq> {
        match self.origin {
            PromptOrigin::Prompt(seq) => seq,
            PromptOrigin::Compact { asked, .. } => Some(asked),
        }
    }

    pub(super) fn is_compact(&self) -> bool {
        matches!(self.origin, PromptOrigin::Compact { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TakenPrompt(pub(super) Option<Seq>);

pub(super) struct Waiting {
    pub(super) native: NativeRequest,
}

pub(super) enum NativeRequest {
    Permission { id: Value, request: Box<PermissionRequest> },
    Elicitation { id: Value, fields: Vec<FieldSpec> },
    Plan,
}

impl Conversation {
    pub(super) fn new(model: ModelName, mode: ApprovalMode, effort: settings::Effort, hold_plans: bool) -> Self {
        Self {
            session_id: None,
            transcript: None,
            brain_dir: None,
            plan_artifact: None,
            model,
            mode,
            process_mode: mode,
            effort,
            hold_plans,
            config_options: Vec::new(),
            prompts: VecDeque::new(),
            idle_own_turn: IdleOwnTurn::None,
            ending: Ending::Not,
            cancelling: false,
            earlier_tokens: None,
            streaming_thought: None,
            streaming_text: None,
            reply: None,
            next_message: 1,
            next_call_order: 1,
            calls: HashMap::new(),
            emitted_calls: HashSet::new(),
            denied_calls: HashSet::new(),
            listed_tasks: Vec::new(),
            ended_tasks: Vec::new(),
            waiting: HashMap::new(),
        }
    }

    pub(super) fn in_turn(&self) -> bool {
        !self.prompts.is_empty() || self.idle_own_turn == IdleOwnTurn::Active || self.ending != Ending::Not
    }

    pub(super) fn can_handle_server_request(&self) -> bool {
        self.in_turn() || self.ending == Ending::Not
    }

    /// Needs a fresh `agy acp` process once idle so `--dangerously-skip-permissions` matches `mode`.
    pub(super) fn needs_mode_swap(&self) -> bool {
        !self.in_turn() && self.waiting.is_empty() && self.process_mode != self.mode
    }

    /// Whether the turn ending now still has background work running (`run_command`, `schedule` or `run_workflow`),
    /// so its final prose is a status message rather than a plan.
    pub(super) fn awaiting_background_work(&self) -> bool {
        self.calls.values().any(|open| open.outlives_turn)
    }

    /// Settles calls and listed background commands belonging to a child `agy` stopped for a mode switch.
    pub(super) fn take_replaced_child_tasks(&mut self) -> (Vec<ToolUseId>, Option<Vec<TaskId>>) {
        let dropped = self.calls.drain().map(|(id, _)| id).collect();
        self.denied_calls.clear();
        self.ended_tasks.clear();
        self.plan_artifact = None;
        let stopped: Vec<TaskId> = self.listed_tasks.drain(..).map(|task| task.id).collect();
        (dropped, (!stopped.is_empty()).then_some(stopped))
    }

    /// Adds what a prompt of the turn took to what its earlier ones did, keeping either where the other said nothing.
    pub(super) fn add_tokens(&mut self, tokens: Option<TokenUsage>) {
        self.earlier_tokens = match (self.earlier_tokens.take(), tokens) {
            (Some(earlier), Some(tokens)) => Some(earlier + tokens),
            (earlier, tokens) => earlier.or(tokens),
        };
    }

    pub(super) fn has_prompt_rpc(&self, rpc_id: u64) -> bool {
        self.prompts.iter().any(|entry| entry.rpc_id == rpc_id)
    }

    pub(super) fn next_message_id(&mut self, prefix: &str) -> String {
        let id = self.next_message;
        self.next_message += 1;
        format!("agy-{prefix}-{id}")
    }

    pub(super) fn next_order(&mut self) -> u64 {
        let order = self.next_call_order;
        self.next_call_order += 1;
        order
    }

    pub(super) fn is_compacting(&self) -> bool {
        self.prompts.front().is_some_and(InFlightPrompt::is_compact)
    }

    /// Starts an `OwnTurn` once when an idle between-turn wakeup begins streaming.
    pub(super) fn begin_own_turn(&mut self) -> Option<OwnTurn> {
        if !self.prompts.is_empty() || self.ending != Ending::Not || self.idle_own_turn != IdleOwnTurn::None {
            return None;
        }
        self.idle_own_turn = IdleOwnTurn::Active;
        self.reply = None;
        self.cancelling = false;
        let ended = std::mem::take(&mut self.ended_tasks);
        Some(if ended.is_empty() { OwnTurn::Unknown } else { OwnTurn::TaskEnded { ended } })
    }

    /// Lists every surviving `Call::Command` in start order when a turn settles, returning the list if it grew.
    pub(super) fn list_surviving_commands(&mut self) -> Option<Vec<AgentTask>> {
        let mut pending: Vec<(u64, AgentTask)> = self
            .calls
            .iter()
            .filter(|(id, open)| {
                open.outlives_turn && !self.listed_tasks.iter().any(|task| task.id.as_str() == id.as_str())
            })
            .filter_map(|(id, open)| {
                let Call::Command(cmd) = &open.call else { return None };
                let described = cmd.described().map(str::to_string);
                let command = (described.is_none() && !cmd.command.is_empty()).then(|| cmd.command.clone());
                let task = AgentTask {
                    description: described,
                    command,
                    call: Some(id.clone()),
                    ..AgentTask::new(id.as_str(), TaskKind::Command)
                };
                Some((open.order, task))
            })
            .collect();
        if pending.is_empty() {
            return None;
        }
        pending.sort_by_key(|(order, _)| *order);
        self.listed_tasks.extend(pending.into_iter().map(|(_, task)| task));
        Some(self.listed_tasks.clone())
    }

    /// Removes `id` from `listed_tasks` when its background command finishes, recording how it ended for `OwnTurn`.
    pub(super) fn finish_listed_task(
        &mut self,
        id: &ToolUseId,
        outcome: TaskOutcome,
    ) -> Option<(Vec<AgentTask>, Vec<TaskId>)> {
        let pos = self.listed_tasks.iter().position(|task| task.id.as_str() == id.as_str())?;
        let task = self.listed_tasks.remove(pos);
        let stopped = if outcome == TaskOutcome::Stopped { vec![task.id.clone()] } else { Vec::new() };
        self.ended_tasks.push(EndedTask { task, outcome, wait: None });
        Some((self.listed_tasks.clone(), stopped))
    }

    /// Takes the front user or continuation prompt on first model output.
    pub(super) fn take_front_prompt(&mut self) -> Option<TakenPrompt> {
        let entry = self.prompts.front_mut()?;
        let PromptOrigin::Prompt(seq) = entry.origin else { return None };
        (!entry.taken).then(|| {
            entry.taken = true;
            TakenPrompt(seq)
        })
    }

    /// Remembers a plan artifact written or edited in `Plan` mode (either marked with
    /// `ArtifactMetadata.RequestFeedback: true` or written as a `*plan*.md` file under this session's `brain/` dir).
    pub(super) fn record_plan_artifact(&mut self, wire: &ToolCallWire) {
        if !self.process_mode.plan {
            return;
        }
        let Some(name) = wire.name.as_deref() else { return };
        if name != "write_file" && name != "edit_file" {
            return;
        }
        let args = wire.args.as_ref().or(wire.raw_input.as_ref()).unwrap_or(&Value::Null);
        let Some(raw_path) =
            args.get("Path").or_else(|| args.get("path")).and_then(Value::as_str).filter(|p| !p.is_empty())
        else {
            return;
        };
        let path = PathBuf::from(raw_path);
        let requests_feedback =
            args.get("ArtifactMetadata").and_then(|meta| meta.get("RequestFeedback")).and_then(Value::as_bool)
                == Some(true);
        let same_plan = self.plan_artifact.as_ref().is_some_and(|existing| existing.path == path);
        let in_brain_plan = self.brain_dir.as_deref().is_some_and(|dir| path.starts_with(dir))
            && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            && path.file_name().and_then(|n| n.to_str()).is_some_and(|file| file.to_ascii_lowercase().contains("plan"));
        if !requests_feedback && !same_plan && !in_brain_plan {
            return;
        }
        let written_content = if name == "write_file" && args.get("Append").and_then(Value::as_bool) != Some(true) {
            args.get("Content").or_else(|| args.get("content")).and_then(Value::as_str).map(str::to_owned)
        } else {
            None
        };
        self.plan_artifact = Some(PlanArtifact { path, written_content });
    }
}
