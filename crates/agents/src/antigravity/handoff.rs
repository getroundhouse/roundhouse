//! Giving `agy` a prompt, and finding out what came of it.
//!
//! `agy` answers a prompt only at the end of its turn, and says nothing as it takes one. It does record a `USER_INPUT`
//! step in the conversation's transcript, in the order the prompts were sent. For a steer, that's once the model gets
//! it, such as after a running command. What `agy` writes meanwhile proves nothing, since it may be from a turn it
//! began by itself.

use std::sync::Arc;

use protocol::capability::settings::{Effort, Settings, Speed};
use protocol::client::error_chain;
use protocol::model::{AgentConversationId, AgentKind, ClientMessageId, ModelName, Seq};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::Intent;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::running::{Shared, effort_str};
use super::state::{Conversation, Ending, InFlightPrompt, PromptOrigin, Turn};
use super::turn::Completion;
use super::{control, execution, notifications, prompting, swap, wakeup};
use crate::jsonrpc::{REPLY_WAIT, Rpc, RpcReply, refused};
use crate::{AgentError, Handoff, HandoffOutcome, NotHandedOff, unattended};

/// Kept until the adapter can report the outcome, however long that takes.
pub(super) struct InFlight {
    pub(super) rpc_id: u64,
    sent: Sent,
    /// The last completed answer before this input. The file can get ahead of stdout.
    preceding: Option<(u64, String)>,
    recorded: Option<u64>,
    /// Cleared once the outcome is known or we've reported that it's unknown.
    pub(super) unknown_at: Option<Instant>,
}

pub(super) enum Sent {
    Prompt(ClientMessageId),
    Compaction(Seq),
}

impl InFlight {
    pub(super) fn new(rpc_id: u64, sent: Sent) -> Self {
        Self { rpc_id, sent, preceding: None, recorded: None, unknown_at: Some(Instant::now() + REPLY_WAIT) }
    }
}

/// Returns once the prompt is written, since a steer can wait on a command for as long as that runs. The caller mustn't
/// be able to cut this short.
pub(super) async fn give(shared: &Arc<Shared>, handoff: &Handoff) -> Result<(), NotHandedOff> {
    let blocks = prompting::read(shared, &handoff.prompt, handoff.context.as_deref()).await;
    let blocks = blocks.map_err(|_| NotHandedOff::Unreadable)?;
    let _ordered = shared.controls.lock().await;
    if shared.run.is_gone() || shared.run.requested() {
        return Err(NotHandedOff::Gone);
    }
    if let Err(outcome) = ready(shared, handoff).await {
        if shared.run.is_gone() {
            return Err(NotHandedOff::Gone);
        }
        execution::settled(shared, handoff.id.clone(), outcome).await;
        return Ok(());
    }
    let rpc = shared.rpc();
    let begun = shared.state.lock().begin(handoff, &rpc);
    let (id, session) = match begun {
        Ok(begun) => begun,
        Err(outcome) => {
            execution::settled(shared, handoff.id.clone(), outcome).await;
            return Ok(());
        }
    };
    let params = json!({ "sessionId": session, "prompt": blocks });
    let writing = async move { rpc.write_request(id, "session/prompt", params).await };
    match unattended::within(Instant::now() + REPLY_WAIT, writing).await {
        Ok(()) => {}
        // Its input was closed before this, so none of it was written.
        Err(AgentError::Exited) => {
            shared.state.lock().forget(id);
            return Err(NotHandedOff::Gone);
        }
        // Some of it may have been written, and the rest may yet be.
        Err(error) => {
            let _looking = shared.looking.lock().await;
            unknown(shared, id, &error).await;
        }
    }
    Ok(())
}

/// Changes what a turn would run with to what the prompt asks for. `agy` takes that only between turns.
async fn ready(shared: &Arc<Shared>, handoff: &Handoff) -> Result<(), HandoffOutcome> {
    let rejected = |error: AgentError| HandoffOutcome::Rejected { why: error_chain(&error) };
    let changes = {
        let state = shared.state.lock();
        let changes = state.fits(handoff)?;
        if state.in_turn() {
            return Ok(());
        }
        changes
    };
    swap::ensure_mode_process(shared).await.map_err(rejected)?;
    match changes {
        Some(changes) => control::change(shared, &changes).await.map_err(rejected),
        None => Ok(()),
    }
}

impl Conversation {
    /// What has to change before the prompt can go, or why it can't go now.
    fn fits(&self, handoff: &Handoff) -> Result<Option<Settings>, HandoffOutcome> {
        let changes = match handoff.prompt.selection.as_deref() {
            Some(selection) => {
                let (model, effort) = asked_for(selection)?;
                (*model != self.model || *effort != self.effort).then(|| Settings {
                    model: (*model != self.model).then(|| model.clone()),
                    effort: Some(effort.clone()),
                    ..Settings::default()
                })
            }
            None => None,
        };
        let joins = handoff.intent == Intent::Immediate && changes.is_none();
        if !self.takes_input() || self.handoff.is_some() || (self.in_turn() && !joins) {
            return Err(HandoffOutcome::Blocked);
        }
        Ok(changes)
    }

    /// Decided under the lock the reader changes the conversation under, so it's by the last thing `agy` said before
    /// the prompt is written.
    fn begin(&mut self, handoff: &Handoff, rpc: &Rpc) -> Result<(u64, AgentConversationId), HandoffOutcome> {
        // `agy` began a turn by itself while its settings changed, with the ones before.
        if self.fits(handoff)?.is_some() {
            return Err(HandoffOutcome::Blocked);
        }
        let session = self.session_id.clone().ok_or(HandoffOutcome::Blocked)?;
        let id = rpc.next_id();
        self.send(id, PromptOrigin::HandedOff);
        self.handoff = Some(InFlight::new(id, Sent::Prompt(handoff.id.clone())));
        Ok((id, session))
    }

    pub(super) fn send(&mut self, rpc_id: u64, origin: PromptOrigin) {
        self.prompts.push_back(InFlightPrompt { rpc_id, origin });
        if self.transcript.is_some() {
            self.unrecorded.push_back(rpc_id);
        }
    }

    /// `agy` took nothing of this one.
    fn forget(&mut self, rpc_id: u64) {
        self.prompts.retain(|prompt| prompt.rpc_id != rpc_id);
        self.unrecorded.retain(|unrecorded| *unrecorded != rpc_id);
        self.handoff.take_if(|handoff| handoff.rpc_id == rpc_id);
    }
}

/// Refuses what this run could never be set to, rather than give the prompt to an agent set to something else.
fn asked_for(selection: &ModelSelection) -> Result<(&ModelName, &Effort), HandoffOutcome> {
    let ModelSelection { agent, model, effort, speed } = selection;
    let rejected = |why: &str| HandoffOutcome::Rejected { why: why.to_owned() };
    if *agent != AgentKind::Antigravity {
        return Err(rejected("The prompt is for another agent, and Antigravity is still running"));
    }
    if *speed != Speed::Standard {
        return Err(rejected("Antigravity has no speeds to choose from"));
    }
    effort_str(effort).map_err(|error| rejected(&error.to_string()))?;
    Ok((model, effort))
}

#[derive(Clone, Copy)]
pub(super) enum Output {
    Streaming,
    Answered(u64),
    Drained,
}

/// Reads what `agy` has recorded since the last look, and says what that shows of the prompt in flight. The caller
/// mustn't be able to cut this short.
pub(super) async fn look(shared: &Shared, output: Output) {
    let _looking = shared.looking.lock().await;
    let cursor = {
        let state = shared.state.lock();
        let count = state.unrecorded.len();
        state.transcript.as_ref().filter(|_| count > 0).map(|cursor| (cursor.clone(), count))
    };
    if let Some((cursor, count)) = cursor
        && let Some(bytes) = wakeup::read_since(&cursor.path, cursor.inputs_from).await
    {
        let (read, steps) = steps_in(&bytes, count);
        shared.state.lock().recorded(cursor.inputs_from + read, steps);
    }
    let taken = shared.state.lock().ready_to_report(output);
    if let Some((sent, flush)) = taken {
        if flush {
            notifications::flush_streams(shared).await;
        }
        accepted(shared, sent).await;
    }
    let overdue = {
        let state = shared.state.lock();
        let overdue = |handoff: &&InFlight| handoff.unknown_at.is_some_and(|at| at <= Instant::now());
        state.handoff.as_ref().filter(overdue).map(|handoff| handoff.rpc_id)
    };
    if let Some(id) = overdue {
        unknown(shared, id, &AgentError::NoAnswer).await;
    }
}

enum Step {
    Input(u64),
    Answer(u64, String),
}

/// Stop at the last input we sent. A later answer may precede another steer.
fn steps_in(bytes: &[u8], mut inputs: usize) -> (u64, Vec<Step>) {
    let mut read = 0;
    let mut steps = Vec::new();
    for line in bytes.split_inclusive(|&byte| byte == b'\n') {
        if inputs == 0 || !line.ends_with(b"\n") {
            break;
        }
        read += line.len();
        if let Some(step) = step_in(line) {
            if matches!(step, Step::Input(_)) {
                inputs -= 1;
            }
            steps.push(step);
        }
    }
    (u64::try_from(read).unwrap_or(u64::MAX), steps)
}

fn step_in(line: &[u8]) -> Option<Step> {
    let mut step: Value = serde_json::from_slice(line).ok()?;
    let index = step["step_index"].as_u64();
    match step["type"].as_str()? {
        "USER_INPUT" if step["source"] == "USER_EXPLICIT" => Some(Step::Input(index.unwrap_or(u64::MAX))),
        "PLANNER_RESPONSE" if step["status"] == "DONE" && !wakeup::has_tool_calls(&step) => {
            let Value::String(text) = step.get_mut("content")?.take() else { return None };
            (!text.is_empty()).then_some(Step::Answer(index?, text))
        }
        _ => None,
    }
}

impl Conversation {
    /// A cancelled steer's input can arrive just before the next prompt's.
    fn recorded(&mut self, inputs_from: u64, steps: Vec<Step>) {
        for step in steps {
            let Some(&id) = self.unrecorded.front() else { break };
            let handoff = self.handoff.as_mut().filter(|handoff| handoff.rpc_id == id);
            match step {
                Step::Answer(index, text) => {
                    if let Some(handoff) = handoff {
                        handoff.preceding = Some((index, text));
                    }
                }
                Step::Input(index) => {
                    self.unrecorded.pop_front();
                    if let Some(handoff) = handoff {
                        handoff.recorded = Some(index);
                        handoff.unknown_at = None;
                    }
                }
            }
        }
        if let Some(cursor) = &mut self.transcript {
            cursor.inputs_from = inputs_from;
        }
    }

    /// The transcript proves intake. Wait for stdout to finish the preceding answer before reporting it.
    /// The steer's own reply or the end of stdout leaves no more chunks to wait for.
    fn ready_to_report(&mut self, output: Output) -> Option<(Sent, bool)> {
        let handoff = self.handoff.as_ref()?;
        let input = handoff.recorded?;
        let finished = match output {
            Output::Streaming => false,
            Output::Answered(id) => id == handoff.rpc_id,
            Output::Drained => true,
        };
        // A late record can confirm delivery after the RPC failed and even during a later turn.
        let active = self.has_prompt_rpc(handoff.rpc_id);
        if active
            && !finished
            && let Some((step, text)) = &handoff.preceding
            && self.awaiting_answer(*step, text)
        {
            return None;
        }
        if active {
            self.turn = Turn::Prompted;
            self.ended_tasks.clear();
        }
        let earlier = self.streaming_step.is_none_or(|stream| stream < input);
        Some((self.handoff.take()?.sent, active && earlier))
    }

    fn awaiting_answer(&self, step: u64, expected: &str) -> bool {
        if self.turn == Turn::Between {
            return false;
        }
        if self.streaming_step != Some(step) {
            return self.streaming_step < Some(step);
        }
        // ACP can put a paragraph break before the text in the file.
        self.streaming_text
            .as_ref()
            .is_none_or(|(_, text)| text != expected && text.strip_prefix("\n\n") != Some(expected))
    }
}

async fn accepted(shared: &Shared, sent: Sent) {
    match sent {
        Sent::Prompt(id) => {
            shared.state.lock().history = None;
            execution::settled(shared, id, HandoffOutcome::Accepted).await;
        }
        Sent::Compaction(asked) => super::compact::taken(shared, asked).await,
    }
}

/// Says so if nothing has been said of the prompt. It stays in flight, since `agy` can still show that it took it. The
/// caller holds `shared.looking`.
async fn unknown(shared: &Shared, rpc_id: u64, why: &AgentError) {
    let prompt = {
        let mut state = shared.state.lock();
        let handoff = state.handoff.as_mut().filter(|handoff| handoff.rpc_id == rpc_id);
        handoff.and_then(|handoff| match (&handoff.sent, handoff.unknown_at.take()) {
            (Sent::Prompt(id), Some(_)) => Some(id.clone()),
            (Sent::Prompt(_), None) | (Sent::Compaction(_), _) => None,
        })
    };
    if let Some(prompt) = prompt {
        execution::settled(shared, prompt, HandoffOutcome::Unknown { why: error_chain(why) }).await;
    }
}

/// Retire the RPC before releasing its handoff. Otherwise a steer could join a turn whose result we already have.
pub(super) async fn answered(shared: &Shared, rpc_id: u64, reply: &RpcReply, offset: Option<u64>) -> Completion {
    let _looking = shared.looking.lock().await;
    let refusal = reply.as_ref().err().filter(|error| refused(error));
    let (sent, completion) = {
        let mut state = shared.state.lock();
        let prompt =
            state.prompts.iter().position(|entry| entry.rpc_id == rpc_id).and_then(|index| state.prompts.remove(index));
        let Some(prompt) = prompt else { return Completion::Rejected };
        let uncertain = reply.is_err() && refusal.is_none();
        let sent = state
            .handoff
            .take_if(|handoff| {
                // Every reply to /compact belongs to the compaction, even an error.
                handoff.rpc_id == rpc_id && !(uncertain && matches!(handoff.sent, Sent::Prompt(_)))
            })
            .map(|handoff| handoff.sent);
        let rejected = refusal.is_some() && matches!(sent, Some(Sent::Prompt(_)));
        if matches!(sent, Some(Sent::Prompt(_))) && !rejected {
            state.ended_tasks.clear();
        }
        let completion = state.complete(&prompt, rejected, reply.is_ok());
        match completion {
            Completion::Last(_) | Completion::RefusedSteer(_) => {
                state.ending = Ending::Recording;
                if let Some(len) = offset
                    && let Some(cursor) = state.transcript.as_mut()
                {
                    cursor.advance(len);
                }
            }
            Completion::NoEnd | Completion::Rejected => {
                if state.cancelling && state.prompts.is_empty() {
                    state.cancelling = false;
                    shared.count_end(&mut state, Ending::Not);
                }
            }
        }
        (sent, completion)
    };
    match (sent, refusal, reply) {
        (Some(Sent::Prompt(id)), Some(error), _) => {
            execution::settled(shared, id, HandoffOutcome::Rejected { why: error_chain(error) }).await;
        }
        (Some(sent), _, _) => accepted(shared, sent).await,
        (None, _, Err(error)) => unknown(shared, rpc_id, error).await,
        (None, _, Ok(_)) => {}
    }
    completion
}
