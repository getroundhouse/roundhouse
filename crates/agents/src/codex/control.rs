use async_trait::async_trait;
use protocol::attachment::AttachmentFile;
use protocol::capability::Control;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::running::{CodexProcess, Shared};
use super::state::{AskedCompaction, Ended};
use super::{approvals, notifications};
use crate::{AgentError, AgentProcess, attachments};

#[async_trait]
impl AgentProcess for CodexProcess {
    fn abandon(&self) {
        self.shared.run.kill_unless_gone();
    }

    fn capabilities(&self) -> protocol::capability::Capabilities {
        let requests = self.credential.as_ref().and_then(|credential| credential.requests);
        let mut claims = self.shared.questions.claims(super::claims::for_run(requests));
        let opened = self.shared.opened.lock();
        if !opened.as_ref().is_some_and(|o| o.server_forms) {
            claims.asking.server_requests = None;
        }
        if opened.as_ref().is_some_and(|o| o.uses_plan) {
            claims.background.subagents = None;
        }
        claims
    }

    fn cli(&self) -> Option<crate::CliProcess> {
        self.shared.run.cli()
    }

    fn is_gone(&self) -> bool {
        self.shared.run.is_gone()
    }

    async fn control(&self, control: &Control) -> Result<(), AgentError> {
        if !control.allowed(&self.capabilities()) {
            return Err(AgentError::UnknownRequest("Codex does not support that control".into()));
        }
        let _ordered = self.shared.controls.lock().await;
        let answered = match control {
            Control::Cancel => cancel(&self.shared).await,
            Control::Decide { approval, decision } => approvals::decide(&self.shared, approval, decision).await,
            Control::Change(settings) => change(&self.shared, settings).await,
            // Codex reads nothing to keep, which its claims say, so none is sent.
            Control::Compact { asked, .. } => compact(&self.shared, *asked).await,
            Control::Reconnect { .. } => super::tool_servers::reload(&self.shared).await,
            Control::SetGoal { objective, budget_tokens } => {
                super::goals::start(&self.shared, objective, *budget_tokens).await
            }
            Control::PauseGoal { target } => super::goals::pause(&self.shared, target).await,
            Control::ResumeGoal { target } => super::goals::resume(&self.shared, target).await,
            Control::SetGoalBudget { target, budget_tokens } => {
                super::goals::budget(&self.shared, target, *budget_tokens).await
            }
            Control::ClearGoal { target } => super::goals::clear(&self.shared, target).await,
            Control::Reload { .. }
            | Control::Note { .. }
            | Control::Aside { .. }
            | Control::Overrule { .. }
            | Control::Rewind { .. }
            | Control::UndoRewind
            | Control::RestoreFiles { .. }
            | Control::PreviewRestoreFiles { .. }
            | Control::RunCommand { .. }
            | Control::StopTask { .. }
            | Control::ReadTaskOutput { .. }
            | Control::SignInToServer { .. }
            | Control::SetToolServers { .. }
            | Control::Review { .. }
            | Control::ReadRules
            | Control::ListModels
            | Control::ListOutside
            | Control::Interaction { .. } => {
                Err(AgentError::UnknownRequest("Codex does not support that control".into()))
            }
        };
        super::execution::report(&self.shared).await;
        answered
    }

    async fn hand_off(&self, handoff: &crate::Handoff) -> Result<(), crate::NotHandedOff> {
        super::handoff::give(&self.shared, handoff).await
    }

    async fn set_tool_servers(&self, hubs: Vec<crate::HubToolServer>) -> Result<(), AgentError> {
        super::given::set(&self.shared, hubs).await
    }

    async fn stop(&self) -> bool {
        self.shared.run.stop().await
    }
}

async fn change(shared: &Shared, settings: &protocol::capability::settings::Settings) -> Result<(), AgentError> {
    let (thread, mut next) = {
        let state = shared.state.lock();
        (state.thread.clone().ok_or(AgentError::Exited)?, state.settings.clone())
    };
    if let Some(effort) = &settings.effort {
        next.effort = effort.known().ok_or(AgentError::UnknownEffort)?;
    }
    if let Some(speed) = &settings.speed {
        next.speed.clone_from(speed);
    }
    if let Some(model) = &settings.model {
        next.model.clone_from(model);
    }
    if let Some(mode) = settings.mode {
        if mode.plan {
            super::goals::pause_if_working(shared).await?;
        }
        next.mode = mode;
    }
    shared.rpc.ask("thread/settings/update", super::turn::settings_for(&thread, &next)).await?;
    shared.state.lock().settings = next;
    if let Some(mode) = settings.mode {
        shared.run.event(EventBody::AgentMode { mode, from: None }, None).await;
    }
    Ok(())
}

/// Codex compacts in a turn by itself after it answers, and that turn's start takes the request.
async fn compact(shared: &Shared, asked: Seq) -> Result<(), AgentError> {
    let thread = {
        let mut state = shared.state.lock();
        if !state.takes_input() || state.turn.is_some() {
            return Err(AgentError::Refused("Codex compacts only between turns".into()));
        }
        let thread = state.thread.clone().ok_or(AgentError::Exited)?;
        state.compaction = Some(AskedCompaction { asked, turn: None, answered: false });
        thread
    };
    super::execution::report(shared).await;
    match shared.rpc.ask("thread/compact/start", json!({"threadId":thread})).await {
        Ok(_) => Ok(()),
        Err(error) if super::rpc::refused(&error) => {
            shared.state.lock().compaction = None;
            Err(error)
        }
        Err(error) => {
            let message = error.to_string();
            shared
                .run
                .event(EventBody::Notice { level: protocol::event::NoticeLevel::Error, message, subagent: None }, None)
                .await;
            shared.run.stop().await;
            Ok(())
        }
    }
}

async fn cancel(shared: &Shared) -> Result<(), AgentError> {
    super::goals::watch(shared);
    // Interrupt alone leaves an active goal free to start another turn.
    if let Err(error) = super::goals::pause_if_working(shared).await {
        shared.run.stop().await;
        return Err(error);
    }
    interrupt(shared).await?;
    // Codex can answer the pause before it says that it had started the goal's next turn, so only its exit shows that
    // nothing is left. The goal stays paused for when the conversation is resumed.
    if shared.state.lock().goal_was_active {
        shared.run.stop().await;
        return Err(AgentError::Exited);
    }
    Ok(())
}

async fn interrupt(shared: &Shared) -> Result<(), AgentError> {
    let (thread, turn) = {
        let mut state = shared.state.lock();
        if state.turn.is_none() && !state.asking() {
            return Ok(());
        }
        state.cancelling = true;
        (state.thread.clone(), state.turn.clone())
    };
    super::execution::report(shared).await;
    if let (Some(thread), Some(turn)) = (&thread, &turn)
        && let Err(error) = super::turn::interrupt(shared, thread, turn).await
    {
        shared.run.stop().await;
        return Err(error);
    }
    if let Err(error) = super::terminals::stop(shared, thread.as_ref()).await {
        shared.run.stop().await;
        return Err(error);
    }
    settle(shared, None).await;
    let held = {
        let mut state = shared.state.lock();
        state.turn = None;
        state.cancelling = false;
        state.turn_mode = None;
        state.plan = None;
        state.held_end.take()
    };
    match held {
        Some(Ended { outcome, error, raw }) => notifications::record_end(shared, outcome, error, Some(raw)).await,
        None => notifications::record_end(shared, TurnOutcome::Cancelled, None, None).await,
    }
    Ok(())
}

pub(super) async fn settle(shared: &Shared, parent: Option<&protocol::model::SubagentId>) {
    let (compaction, requests, calls, tasks_changed) = {
        let mut state = shared.state.lock();
        state.work(parent).writing.clear();
        let compaction = parent.is_none().then(|| state.compaction.take_if(|asked| asked.turn.is_none())).flatten();
        // A subagent can send late results after its turn ends.
        let (calls, tasks_changed) = if parent.is_none() { state.work(None).drop_calls() } else { (Vec::new(), false) };
        (
            compaction,
            state
                .waiting
                .extract_if(|_, waiting| waiting.parent.as_ref() == parent)
                .map(|(id, _)| id)
                .collect::<Vec<_>>(),
            calls,
            tasks_changed,
        )
    };
    if let Some(AskedCompaction { asked, .. }) = compaction {
        shared.run.event(EventBody::PromptDropped { prompt: asked }, None).await;
    }
    for approval_id in requests {
        shared.run.event(EventBody::ApprovalResolved { approval_id, decision: None, by_setting: false }, None).await;
    }
    for tool_use_id in calls {
        shared.run.event(EventBody::ToolCallDropped { tool_use_id }, None).await;
    }
    if tasks_changed {
        super::tasks::publish(shared).await;
    }
}

pub(super) async fn report_state(shared: &Shared) {
    let state = {
        let state = shared.state.lock();
        if !state.waiting.is_empty() {
            AgentRunState::RequiresAction
        } else if state.turn.is_some() {
            AgentRunState::Running
        } else {
            AgentRunState::Idle
        }
    };
    shared.run.event(EventBody::AgentState { state }, None).await;
}

/// Reads any file whose text goes in the prompt.
pub(super) async fn read_input(
    prompt: &Prompt<AttachmentFile>,
    context: Option<&str>,
) -> Result<Vec<Value>, AgentError> {
    if !prompt.files.iter().any(attachments::may_inline_text) {
        return Ok(turn_input(prompt, context));
    }
    let (prompt, context) = (prompt.clone(), context.map(str::to_owned));
    tokio::task::spawn_blocking(move || turn_input(&prompt, context.as_deref())).await.map_err(|_| AgentError::Exited)
}

fn turn_input(prompt: &Prompt<AttachmentFile>, hidden_context: Option<&str>) -> Vec<Value> {
    let text = |text: &str| json!({"type":"text","text":text,"text_elements":[]});
    let mut input: Vec<Value> = crate::told::before(prompt, hidden_context).map(text).collect();
    for file in &prompt.files {
        input.push(if file.attachment.media_type.is_bitmap() {
            json!({"type":"localImage","path":file.path})
        } else {
            text(&attachments::tag(file))
        });
    }
    if prompt.says_anything() || input.is_empty() {
        input.push(text(&prompt.text));
    }
    input
}

#[cfg(test)]
mod tests {
    use protocol::prompt::Prompt;

    use super::turn_input;

    #[test]
    fn a_spoken_prompt_starts_its_turn_with_how_to_talk_and_a_typed_one_doesnt() {
        let texts = |prompt: Prompt<_>| -> Vec<String> {
            turn_input(&prompt, None).iter().map(|block| block["text"].as_str().unwrap().to_string()).collect()
        };

        let spoken = texts(Prompt::new("is it done?").said_out_loud());

        assert!(spoken[0].starts_with("(Roundhouse: the person said this out loud"), "{spoken:?}");
        assert_eq!(spoken[1..], ["is it done?"]);
        assert_eq!(texts(Prompt::new("is it done?")), ["is it done?"]);
    }
}
