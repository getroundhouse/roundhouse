use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::attachment::{AttachmentFile, NewAttachment};
use protocol::capability::Report;
use protocol::capability::approvals::{Decision, Request};
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{About, AgentRunState, ContentBlock, EventBody, TurnOutcome};
use protocol::model::{ApprovalId, FileContents, MessageId, RunId, Seq, SessionId, SubagentId, ToolUseId};
use protocol::prompt::Prompt;
use protocol::tail::{BlockKind, DeltaChange, Retrying, StreamDelta};
use protocol::worker::{Answer, Ask, AskId, AskOutcome, WorkerFrame};
use tokio::sync::{mpsc, oneshot, watch};

use super::gate::AgentGate;
use crate::handle::WorkerState;
use crate::sender::WorkerSender;

pub(crate) struct TurnContext {
    pub(crate) sender: WorkerSender,
    pub(crate) spec: protocol::worker::AgentSpec,
    pub(crate) settings: Arc<Mutex<Settings>>,
    pub(crate) history: Arc<Mutex<Vec<String>>>,
    pub(crate) attachments: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    pub(crate) asks: Arc<Mutex<HashMap<AskId, oneshot::Sender<AskOutcome>>>>,
    pub(crate) next_ask: Arc<AtomicU64>,
    pub(crate) next_id: Arc<AtomicU64>,
    pub(crate) worker_state: Arc<Mutex<WorkerState>>,
    pub(crate) cancel: watch::Receiver<bool>,
    pub(crate) decisions: mpsc::UnboundedReceiver<(ApprovalId, Decision)>,
    pub(crate) steers: mpsc::UnboundedReceiver<(Seq, Prompt<AttachmentFile>)>,
}

/// Live handle passed to a scripted agent turn closure, speaking real `protocol::worker` frames to the hub.
pub struct AgentTurn {
    pub session_id: SessionId,
    pub run: RunId,
    pub seq: Seq,
    pub prompt: Prompt<AttachmentFile>,
    ctx: TurnContext,
    last_text: Option<String>,
    ended: bool,
}

impl AgentTurn {
    pub(crate) fn new(seq: Seq, prompt: Prompt<AttachmentFile>, ctx: TurnContext) -> Self {
        let session_id = ctx.spec.session_id.clone();
        let run = ctx.spec.run;
        Self { session_id, run, seq, prompt, ctx, last_text: None, ended: false }
    }

    pub fn text(&self) -> &str {
        &self.prompt.text
    }

    pub fn spec(&self) -> &protocol::worker::AgentSpec {
        &self.ctx.spec
    }

    pub fn settings(&self) -> Settings {
        self.ctx.settings.lock().clone()
    }

    pub fn history(&self) -> Vec<String> {
        self.ctx.history.lock().clone()
    }

    pub fn attachment_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.ctx.attachments.lock().get(path).cloned()
    }

    pub fn read_worktree_text(&self, path: &str) -> Option<String> {
        let state = self.ctx.worker_state.lock();
        state.files.worktree_texts.text(path).or_else(|| {
            let FileContents::Text { text, .. } = state.files.file_read(path).ok()?.contents else { return None };
            Some(text)
        })
    }

    pub fn next_id(&self, prefix: &str) -> String {
        let n = self.ctx.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{prefix}-{n}")
    }

    pub fn event(&self, body: EventBody) {
        self.event_with_attachments(body, Vec::new());
    }

    pub fn event_with_attachments(&self, body: EventBody, attachments: Vec<NewAttachment>) {
        let _ = self.ctx.sender.send(WorkerFrame::AgentEvent {
            session_id: self.session_id.clone(),
            run: self.run,
            body,
            raw: None,
            attachments,
            seq: None,
            timing: None,
        });
    }

    pub fn delta(&self, delta: StreamDelta) {
        let _ =
            self.ctx.sender.send(WorkerFrame::AgentDelta { session_id: self.session_id.clone(), run: self.run, delta });
    }

    pub fn stream_block_start(&self, message_id: &MessageId, index: u32, kind: BlockKind, tool_name: Option<String>) {
        self.delta(StreamDelta {
            run: Some(self.run),
            message_id: message_id.clone(),
            subagent: None,
            change: DeltaChange::BlockStart { index, kind, tool_name },
        });
    }

    pub fn stream_text(&self, message_id: &MessageId, index: u32, text: impl Into<String>) {
        self.delta(StreamDelta {
            run: Some(self.run),
            message_id: message_id.clone(),
            subagent: None,
            change: DeltaChange::Text { index, text: text.into() },
        });
    }

    pub fn stream_thinking(&self, message_id: &MessageId, index: u32, text: impl Into<String>) {
        self.delta(StreamDelta {
            run: Some(self.run),
            message_id: message_id.clone(),
            subagent: None,
            change: DeltaChange::Thinking { index, text: text.into() },
        });
    }

    pub fn retrying(&self, retrying: Retrying) {
        let _ = self.ctx.sender.send(WorkerFrame::AgentRetrying {
            session_id: self.session_id.clone(),
            run: self.run,
            retrying,
        });
    }

    pub fn report(&self, report: Report) {
        let _ = self.ctx.sender.send(WorkerFrame::AgentReport {
            session_id: self.session_id.clone(),
            run: self.run,
            report,
            seq: None,
            timing: None,
        });
    }

    /// Emits a text assistant block and records `text` as the turn's default result summary.
    pub fn say(&mut self, text: impl Into<String>) -> MessageId {
        let text = text.into();
        let message_id = MessageId::from(self.next_id("msg"));
        let model = self.settings().model.map(|m| m.as_str().to_string());
        self.last_text = Some(text.clone());
        self.event(EventBody::Assistant {
            message_id: Some(message_id.clone()),
            subagent: None,
            model,
            blocks: vec![ContentBlock::text(text)],
            first_index: None,
        });
        message_id
    }

    /// Calls the hub's built-in MCP server through the same forwarded request as a running worker.
    pub async fn call_tool(&self, name: &str, arguments: serde_json::Value) -> Result<serde_json::Value, ApiError> {
        use protocol::fixtures::mcp;

        let params = serde_json::json!({"name":name, "arguments":arguments});
        let request = protocol::worker::ForwardMcp {
            question_run: None,
            key: self.next_id("mcp").into(),
            headers: mcp::headers("tools/call", Some(name)),
            body: String::from_utf8(mcp::request("tools/call", &params))
                .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?,
        };
        let response = self.ask_hub(request).await?;
        let body = response.body.ok_or_else(|| ApiError::new(ErrorCode::Internal, "no MCP response"))?;
        let result = &body["result"];
        if result["isError"] != false {
            let why = result["content"][0]["text"].as_str().unwrap_or("MCP request failed");
            return Err(ApiError::new(ErrorCode::InvalidRequest, why));
        }
        Ok(result["structuredContent"].clone())
    }

    /// Sends a typed [`Ask`] frame to the hub (`Propose`, `Revise`, `Withdraw`, `ReadPullRequests`, etc.) and awaits
    /// the hub's real [`AskOutcome`] reply.
    pub async fn ask_hub<A: Ask>(&self, ask: A) -> Result<A::Answer, ApiError> {
        let id = AskId::new(self.ctx.next_ask.fetch_add(1, Ordering::Relaxed) + 1);
        let (tx, rx) = oneshot::channel();
        self.ctx.asks.lock().insert(id, tx);
        let sent = self.ctx.sender.send(WorkerFrame::Ask {
            operation_id: None,
            id,
            session_id: self.session_id.clone(),
            ask: ask.into_ask(),
        });
        if !sent {
            self.ctx.asks.lock().remove(&id);
            return Err(ApiError::new(ErrorCode::Internal, "worker stream closed"));
        }
        let mut cancel = self.ctx.cancel.clone();
        let outcome = tokio::select! {
            outcome = rx => outcome.ok(),
            () = wait_cancelled(&mut cancel) => None,
        };
        let Some(outcome) = outcome else {
            self.ctx.asks.lock().remove(&id);
            return Err(ApiError::new(ErrorCode::Internal, "ask cancelled"));
        };
        let reply = outcome.into_result()?;
        A::Answer::read(reply)
            .map_err(|other| ApiError::new(ErrorCode::Internal, format!("unexpected ask reply: {other:?}")))
    }

    /// Emits `ApprovalRequested` and waits for the matching `Control::Decide`, returning `None` if cancelled first.
    pub async fn ask_approval(
        &mut self,
        approval_id: ApprovalId,
        tool_use_id: Option<ToolUseId>,
        asked_by: Option<SubagentId>,
        request: Request,
    ) -> Option<Decision> {
        self.event(EventBody::ApprovalRequested {
            approval_id: approval_id.clone(),
            request: Box::new(request),
            about: About::call(tool_use_id),
            asked_by,
        });
        self.event(EventBody::AgentState { state: AgentRunState::RequiresAction });
        while let Some((answered, decision)) = self.next_decision().await {
            if answered == approval_id {
                self.event(EventBody::AgentState { state: AgentRunState::Running });
                return Some(decision);
            }
        }
        None
    }

    /// Waits for the next `Control::Decide`, returning `None` if the turn is cancelled first.
    pub async fn next_decision(&mut self) -> Option<(ApprovalId, Decision)> {
        if self.is_cancelled() {
            return None;
        }
        tokio::select! {
            biased;
            () = wait_cancelled(&mut self.ctx.cancel) => None,
            decision = self.ctx.decisions.recv() => decision,
        }
    }

    /// Waits until `gate` opens (returning `true`) or the turn is cancelled (returning `false`).
    pub async fn wait(&mut self, gate: &AgentGate) -> bool {
        if self.is_cancelled() {
            return false;
        }
        tokio::select! {
            biased;
            () = wait_cancelled(&mut self.ctx.cancel) => false,
            () = gate.wait() => true,
        }
    }

    /// Waits until `Control::Cancel` or `AgentStop` arrives.
    pub async fn wait_cancel(&mut self) {
        wait_cancelled(&mut self.ctx.cancel).await;
    }

    /// Waits for the next mid-turn steering prompt (emitting `PromptTaken`), returning `None` if cancelled first.
    pub async fn next_steer(&mut self) -> Option<(Seq, Prompt<AttachmentFile>)> {
        if self.is_cancelled() {
            return None;
        }
        let received = tokio::select! {
            biased;
            () = wait_cancelled(&mut self.ctx.cancel) => None,
            steered = self.ctx.steers.recv() => steered,
        }?;
        self.ctx.history.lock().push(received.1.text.clone());
        self.event(EventBody::PromptTaken { prompt: received.0 });
        Some(received)
    }

    /// Non-blocking check for a mid-turn steering prompt (emitting `PromptTaken` if one arrived).
    pub fn try_steer(&mut self) -> Option<(Seq, Prompt<AttachmentFile>)> {
        let received = self.ctx.steers.try_recv().ok()?;
        self.ctx.history.lock().push(received.1.text.clone());
        self.event(EventBody::PromptTaken { prompt: received.0 });
        Some(received)
    }

    pub fn is_cancelled(&self) -> bool {
        *self.ctx.cancel.borrow()
    }

    /// Explicitly ends the turn with `outcome` and `result`, preventing the automatic `TurnEnded` on return.
    pub fn end(&mut self, outcome: TurnOutcome, result: Option<String>) {
        let models = self.settings().model.into_iter().collect();
        self.end_with(EventBody::TurnEnded {
            outcome,
            result,
            errors: Vec::new(),
            duration_ms: Some(10),
            cost_usd: None,
            num_turns: Some(1),
            started_at_ms: None,
            models,
            tokens: None,
            reroutes: Vec::new(),
            only_compacted: false,
            request_failed: false,
            reply: None,
        });
    }

    /// Explicitly emits a custom `EventBody::TurnEnded` (or terminal event) and `AgentState::Idle`.
    pub fn end_with(&mut self, body: EventBody) {
        self.ended = true;
        self.event(body);
        self.event(EventBody::AgentState { state: AgentRunState::Idle });
    }

    pub(crate) fn finish_default(&mut self) {
        if self.ended {
            return;
        }
        let cancelled = self.is_cancelled();
        if cancelled {
            while let Ok((seq, _)) = self.ctx.steers.try_recv() {
                self.event(EventBody::PromptDropped { prompt: seq });
            }
        }
        let outcome = if cancelled { TurnOutcome::Cancelled } else { TurnOutcome::Success };
        let result = if outcome == TurnOutcome::Success { self.last_text.clone() } else { None };
        self.end(outcome, result);
    }
}

impl Drop for AgentTurn {
    fn drop(&mut self) {
        self.finish_default();
    }
}

async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow() {
            return;
        }
        if cancel.changed().await.is_err() {
            return;
        }
    }
}
