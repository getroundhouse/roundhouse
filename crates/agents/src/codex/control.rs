use async_trait::async_trait;
use protocol::attachment::AttachmentFile;
use protocol::capability::Control;
use protocol::capability::prompts::Extras;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::running::{CodexProcess, Shared};
use super::state::{AskedCompaction, Ended, PendingPrompt};
use super::{approvals, notifications};
use crate::{AgentError, AgentProcess, attachments};

#[async_trait]
impl AgentProcess for CodexProcess {
    fn capabilities(&self) -> protocol::capability::Capabilities {
        self.shared.questions.claims(super::claims::claims())
    }

    fn pid(&self) -> u32 {
        self.shared.run.pid()
    }

    fn is_gone(&self) -> bool {
        self.shared.run.is_gone()
    }

    async fn control(&self, control: &Control) -> Result<(), AgentError> {
        if !control.allowed(&self.capabilities()) {
            return Err(AgentError::UnknownRequest("Codex does not support that control".into()));
        }
        let _ordered = self.shared.controls.lock().await;
        match control {
            Control::Prompt { seq, prompt, extras } => prompt_to(&self.shared, *seq, prompt, extras).await,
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
        }
    }

    async fn set_tool_servers(&self, hubs: Vec<crate::HubToolServer>) -> Result<(), AgentError> {
        super::given::set(&self.shared, hubs).await
    }

    async fn stop(&self) {
        self.shared.run.stop().await;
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
    if let Some(model) = &settings.model {
        next.model.clone_from(model);
    }
    if let Some(mode) = settings.mode {
        if mode.plan {
            super::goals::pause_if_working(shared).await?;
        }
        next.mode = mode;
    }
    shared.rpc.ask("thread/settings/update", super::turn::settings_for(shared, &thread, &next)).await?;
    shared.state.lock().settings = next;
    if let Some(mode) = settings.mode {
        shared.run.event(EventBody::AgentMode { mode }, None).await;
    }
    Ok(())
}

/// Whether Codex said it took nothing of a prompt: it refused it, or it takes it only once the turn ends, so the hub
/// can send it again.
fn took_nothing(error: &AgentError) -> bool {
    super::rpc::refused(error) || matches!(error, AgentError::AfterTheTurn)
}

async fn prompt_to(
    shared: &Shared,
    seq: Seq,
    prompt: &Prompt<AttachmentFile>,
    extras: &Extras,
) -> Result<(), AgentError> {
    let may_inline_text = prompt.files.iter().any(attachments::may_inline_text);
    let input = if may_inline_text {
        let (prompt, context) = (prompt.clone(), extras.context.clone());
        tokio::task::spawn_blocking(move || turn_input(&prompt, context.as_deref()))
            .await
            .map_err(|_| AgentError::Exited)?
    } else {
        turn_input(prompt, extras.context.as_deref())
    };
    {
        let mut state = shared.state.lock();
        if state.asking() {
            return Err(AgentError::Refused("Answer Codex's open request before sending another prompt".into()));
        }
        state.untaken.push_back(PendingPrompt { seq, may_inline_text });
        state.sending = Some(seq);
    }
    let result = super::turn::send(shared, input, prompt.separate_turn).await;
    {
        let mut state = shared.state.lock();
        state.sending = None;
        if result.as_ref().is_err_and(took_nothing) {
            state.untaken.retain(|pending| pending.seq != seq);
        }
    }
    match result {
        Ok(()) => {
            let dropped = {
                let mut state = shared.state.lock();
                let dropped = state.turn.is_none() && state.untaken.iter().any(|pending| pending.seq == seq);
                if dropped {
                    state.untaken.retain(|pending| pending.seq != seq);
                }
                dropped
            };
            if dropped {
                shared.run.event(EventBody::PromptDropped { prompt: seq }, None).await;
            }
            Ok(())
        }
        Err(error) if took_nothing(&error) => Err(error),
        Err(error) => {
            // A failed write or a missing reply doesn't show Codex didn't take the prompt, so the process is stopped,
            // and supervision settles the prompt rather than the hub sending it again.
            shared
                .run
                .event(
                    EventBody::Notice {
                        level: protocol::event::NoticeLevel::Error,
                        message: error.to_string(),
                        subagent: None,
                    },
                    None,
                )
                .await;
            shared.run.stop().await;
            Ok(())
        }
    }
}

/// Codex compacts in a turn by itself after it answers, and that turn's start takes the request.
async fn compact(shared: &Shared, asked: Seq) -> Result<(), AgentError> {
    let thread = {
        let mut state = shared.state.lock();
        if state.asking() || state.turn.is_some() || state.compaction.is_some() {
            return Err(AgentError::Refused("Codex compacts only between turns".into()));
        }
        let thread = state.thread.clone().ok_or(AgentError::Exited)?;
        state.compaction = Some(AskedCompaction { asked, turn: None, answered: false });
        thread
    };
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

pub(super) async fn turn(shared: &Shared, input: Vec<Value>) -> Result<(), AgentError> {
    super::turn::send(shared, input, false).await
}

async fn cancel(shared: &Shared) -> Result<(), AgentError> {
    // Interrupt alone leaves an active goal free to start another turn.
    if let Err(error) = super::goals::pause_if_working(shared).await {
        shared.run.stop().await;
        return Err(error);
    }
    interrupt(shared).await
}

async fn interrupt(shared: &Shared) -> Result<(), AgentError> {
    let (thread, turn) = {
        let mut state = shared.state.lock();
        if state.turn.is_none() && !state.asking() && state.untaken.is_empty() {
            return Ok(());
        }
        state.cancelling = true;
        (state.thread.clone(), state.turn.clone())
    };
    let mut done = shared.turn_done.subscribe();
    if let (Some(thread), Some(turn)) = (&thread, &turn) {
        let interrupted = shared.rpc.ask("turn/interrupt", json!({"threadId":thread,"turnId":turn})).await;
        // Codex refuses an interrupt that comes after the turn ended, whose end is waited for all the same. Any other
        // error leaves a turn that may still be going.
        if let Err(error) = interrupted
            && !super::rpc::no_active_turn(&error)
        {
            shared.run.stop().await;
            return Err(error);
        }
        if tokio::time::timeout(super::turn::END_WAIT, done.wait_for(|ended| ended.as_ref() == Some(turn)))
            .await
            .is_err()
        {
            shared.run.stop().await;
            return Err(AgentError::NoAnswer);
        }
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
    let (prompts, requests, calls, tasks_changed) = {
        let mut state = shared.state.lock();
        state.work(parent).writing.clear();
        let untaken_compaction =
            parent.is_none().then(|| state.compaction.take_if(|asked| asked.turn.is_none())).flatten();
        // A subagent can send late results after its turn ends.
        let (calls, tasks_changed) = if parent.is_none() { state.work(None).drop_calls() } else { (Vec::new(), false) };
        (
            {
                let sending = state.sending;
                let mut prompts: Vec<_> = state
                    .untaken
                    .iter()
                    .map(|pending| pending.seq)
                    .filter(|seq| parent.is_none() && Some(*seq) != sending)
                    .collect();
                state.untaken.retain(|pending| parent.is_some() || Some(pending.seq) == sending);
                prompts.extend(untaken_compaction.map(|asked| asked.asked));
                prompts
            },
            state
                .waiting
                .extract_if(|_, waiting| waiting.parent.as_ref() == parent)
                .map(|(id, _)| id)
                .collect::<Vec<_>>(),
            calls,
            tasks_changed,
        )
    };
    for prompt in prompts {
        shared.run.event(EventBody::PromptDropped { prompt }, None).await;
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

    #[test]
    fn a_prompts_hidden_context_starts_its_turn_before_how_to_talk() {
        let sender = protocol::prompt::PromptFrom::Session { session: "s-split".into() }.hidden_context();

        let input = turn_input(&Prompt::new("is it done?").said_out_loud(), sender.as_deref());

        let told: Vec<&str> = input.iter().map(|block| block["text"].as_str().unwrap()).collect();
        assert_eq!(Some(told[0]), sender.as_deref());
        assert!(told[1].starts_with("(Roundhouse: the person said this out loud"), "{told:?}");
        assert_eq!(told[2..], ["is it done?"]);
    }
}
