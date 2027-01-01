use std::sync::Arc;

use agent_interface::{Activity, AgentOutput, Handoff, HandoffOutcome};
use protocol::attachment::{AttachmentFile, NewAttachment};
use protocol::capability::Report;
use protocol::capability::approvals::{Decision, Request};
use protocol::capability::output::ThinkingForm;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{About, AgentRunState, ContentBlock, EventBody, TurnOutcome};
use protocol::model::{ApprovalId, ChatId, ClientMessageId, MessageId, RunId, Seq, SubagentId, ToolUseId};
use protocol::prompt::Prompt;
use protocol::tail::{BlockKind, DeltaChange, Retrying, StreamDelta};
use protocol::worker::agent_calls::AgentCallsClient;
use tokio::sync::watch;

use super::gate::AgentGate;
use super::process::{Asked, Run, next_name};

/// A turn for a test's closure to play. It ends once dropped, unless the closure ended it.
pub struct AgentTurn {
    pub chat_id: ChatId,
    pub run: RunId,
    pub prompt: Prompt<AttachmentFile>,
    /// The request this turn answers, if it only compacts.
    pub compaction: Option<Seq>,
    pub(super) id: String,
    agent: Arc<Run>,
    asked: Asked,
    last_text: Option<String>,
}

impl AgentTurn {
    pub(super) fn new(
        agent: Arc<Run>,
        id: String,
        compaction: Option<Seq>,
        prompt: Prompt<AttachmentFile>,
        asked: Asked,
    ) -> Self {
        let (chat_id, run) = (agent.spec.chat_id.clone(), agent.spec.run);
        Self { chat_id, run, prompt, compaction, id, agent, asked, last_text: None }
    }

    pub fn text(&self) -> &str {
        &self.prompt.text
    }

    pub fn spec(&self) -> &protocol::worker::AgentSpec {
        &self.agent.spec
    }

    pub fn settings(&self) -> Settings {
        self.agent.settings()
    }

    pub fn history(&self) -> Vec<String> {
        self.agent.history.lock().clone()
    }

    pub fn attachment_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.agent.agents.file(path)
    }

    pub fn next_id(&self, prefix: &str) -> String {
        next_name(prefix)
    }

    pub fn event(&self, body: EventBody) {
        self.event_with_attachments(body, Vec::new());
    }

    pub fn event_with_attachments(&self, body: EventBody, attachments: Vec<NewAttachment>) {
        self.agent.event(body, attachments);
    }

    pub fn delta(&self, delta: StreamDelta) {
        self.agent.say(AgentOutput::Delta(delta));
    }

    pub fn stream_block_start(&self, message_id: &MessageId, index: u32, kind: BlockKind, tool_name: Option<String>) {
        self.stream(message_id, DeltaChange::BlockStart { index, kind, tool_name });
    }

    pub fn stream_text(&self, message_id: &MessageId, index: u32, text: impl Into<String>) {
        self.stream(message_id, DeltaChange::Text { index, text: text.into() });
    }

    pub fn stream_thinking(
        &self,
        message_id: &MessageId,
        index: u32,
        form: Option<ThinkingForm>,
        text: impl Into<String>,
    ) {
        self.stream(message_id, DeltaChange::Thinking { form, index, text: text.into() });
    }

    fn stream(&self, message_id: &MessageId, change: DeltaChange) {
        self.delta(StreamDelta { run: Some(self.run), message_id: message_id.clone(), subagent: None, change });
    }

    pub fn retrying(&self, retrying: Retrying) {
        self.agent.say(AgentOutput::Retrying(retrying));
    }

    pub fn report(&self, report: Report) {
        self.agent.say(AgentOutput::Report(report));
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

    /// Calls a hub tool, as a running agent does through its worker.
    pub async fn call_tool(&self, name: &str, arguments: serde_json::Value) -> Result<serde_json::Value, ApiError> {
        self.call_tool_as(&self.next_id("toolu"), name, arguments).await
    }

    /// As [`Self::call_tool`], where the transcript has the call by the ID `call`.
    pub async fn call_tool_as(
        &self,
        call: &str,
        name: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, ApiError> {
        use protocol::fixtures::mcp;

        // The script can call a tool before the worker reads Begin and assigns this turn its number.
        self.agent.published().await;
        let mut body = mcp::current("tools/call", &serde_json::json!({"name":name, "arguments":arguments}));
        body["params"]["_meta"]["claudecode/toolUseId"] = call.into();
        let request = protocol::worker::ForwardMcp {
            turn: *self.agent.observed.borrow(),
            question_run: None,
            key: self.next_id("mcp").into(),
            headers: mcp::headers("tools/call", Some(name)),
            body: body.to_string(),
        };
        let lost = |why: rrpc::Error| ApiError::new(ErrorCode::Unavailable, why.to_string());
        let hub = AgentCallsClient::new(self.agent.links.current().ok_or_else(|| lost(rrpc::Error::Disconnected))?);
        let response = hub.forward_mcp(self.chat_id.clone(), self.run, request).await.map_err(lost)??;
        let body = response.body.ok_or_else(|| ApiError::new(ErrorCode::Internal, "no MCP response"))?;
        let result = &body["result"];
        if result["isError"] != false {
            let why = result["content"][0]["text"].as_str().unwrap_or("MCP request failed");
            return Err(ApiError::new(ErrorCode::InvalidRequest, why));
        }
        Ok(result["structuredContent"].clone())
    }

    /// Emits `ApprovalRequested` and waits for the matching `Control::Decide`, returning `None` if cancelled first,
    /// when it withdraws what it asked.
    pub async fn ask_approval(
        &mut self,
        approval_id: ApprovalId,
        tool_use_id: Option<ToolUseId>,
        asked_by: Option<SubagentId>,
        request: Request,
    ) -> Option<Decision> {
        self.request_approval(approval_id.clone(), tool_use_id, asked_by, request);
        while let Some((answered, decision)) = self.next_decision().await {
            if answered == approval_id {
                self.agent.during(Activity::Working);
                self.event(EventBody::AgentState { state: AgentRunState::Running });
                return Some(decision);
            }
        }
        self.event(EventBody::ApprovalResolved { approval_id, decision: None, by_setting: false });
        None
    }

    /// Asks without waiting for the answer, for a turn that asks for several at once.
    pub fn request_approval(
        &mut self,
        approval_id: ApprovalId,
        tool_use_id: Option<ToolUseId>,
        asked_by: Option<SubagentId>,
        request: Request,
    ) {
        self.event(EventBody::ApprovalRequested {
            approval_id,
            request: Box::new(request),
            about: About::call(tool_use_id),
            asked_by,
        });
        self.agent.during(Activity::WaitingApproval);
        self.event(EventBody::AgentState { state: AgentRunState::RequiresAction });
    }

    /// Waits for the next `Control::Decide`, returning `None` if the turn is cancelled first.
    pub async fn next_decision(&mut self) -> Option<(ApprovalId, Decision)> {
        tokio::select! {
            biased;
            () = wait_cancelled(&mut self.asked.cancel) => None,
            decision = self.asked.decisions.recv() => decision,
        }
    }

    /// Waits until `gate` opens (returning `true`) or the turn is cancelled (returning `false`).
    pub async fn wait(&mut self, gate: &AgentGate) -> bool {
        tokio::select! {
            biased;
            () = wait_cancelled(&mut self.asked.cancel) => false,
            () = gate.wait() => true,
        }
    }

    /// Waits until the hub cancels the turn or ends the agent.
    pub async fn wait_cancel(&mut self) {
        wait_cancelled(&mut self.asked.cancel).await;
    }

    /// Takes the next prompt that steers this turn. `None` if it's cancelled first.
    pub async fn next_steer(&mut self) -> Option<(ClientMessageId, Prompt<AttachmentFile>)> {
        let steer = tokio::select! {
            biased;
            () = wait_cancelled(&mut self.asked.cancel) => None,
            steer = self.asked.steers.recv() => steer,
        }?;
        Some(self.take(steer))
    }

    /// Takes a prompt that steers this turn if one is already there.
    pub fn try_steer(&mut self) -> Option<(ClientMessageId, Prompt<AttachmentFile>)> {
        let steer = self.asked.steers.try_recv().ok()?;
        Some(self.take(steer))
    }

    fn take(&self, steer: Handoff) -> (ClientMessageId, Prompt<AttachmentFile>) {
        let Handoff { id, prompt, .. } = steer;
        if let Some(selection) = prompt.selection.clone() {
            self.agent.run_with(*selection);
            self.agent.during(Activity::Working);
        }
        self.agent.history.lock().push(prompt.text.clone());
        self.agent.settle(id.clone(), HandoffOutcome::Accepted);
        (id, prompt)
    }

    pub fn is_cancelled(&self) -> bool {
        *self.asked.cancel.borrow()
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

    /// Ends the turn as `body` says, a `TurnEnded`. Does nothing if it has ended.
    pub fn end_with(&mut self, body: EventBody) {
        self.agent.end(&self.id, body, &mut self.asked.steers);
    }
}

impl Drop for AgentTurn {
    fn drop(&mut self) {
        let outcome = if self.is_cancelled() { TurnOutcome::Cancelled } else { TurnOutcome::Success };
        let result = self.last_text.take().filter(|_| outcome == TurnOutcome::Success);
        self.end(outcome, result);
    }
}

async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    // An agent that has gone can't take any more either.
    let _ = cancel.wait_for(|cancelled| *cancelled).await;
}
