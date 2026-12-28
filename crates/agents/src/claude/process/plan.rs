//! Launched straight into plan mode, the CLI leaves it for `default` once the plan is approved, which asks before every
//! tool, while entered from full access, it goes back to full access. So an agent that's to plan is launched with full
//! access and asked into plan mode before anything else is written to it.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::capability::approvals::ApprovalMode;
use protocol::event::{EventBody, NoticeLevel};
use serde_json::json;
use tokio::process::ChildStdin;
use tokio::sync::mpsc;
use tracing::{Instrument as _, debug, warn};

use super::output::deliver;
use super::{Shared, ask, write_to};
use crate::AgentOutput;
use crate::claude::mode;

/// Asks the CLI into plan mode when `chat_mode` plans. Call it before anything else is written to `stdin`, so no prompt
/// can reach the CLI first.
pub(super) async fn start_in(
    chat_mode: ApprovalMode,
    shared: &Arc<Shared>,
    stdin: &mut Option<ChildStdin>,
    output: &mpsc::Sender<AgentOutput>,
) {
    if !chat_mode.plan {
        return;
    }
    let asked = ask(shared, &json!({"subtype": "set_permission_mode", "mode": mode::name(chat_mode)}));
    shared.entering_plan.store(true, Ordering::SeqCst);
    if let Err(e) = write_to(shared.tap.as_ref(), stdin, &asked.line).await {
        shared.pending_controls.lock().remove(&asked.request_id);
        shared.entering_plan.store(false, Ordering::SeqCst);
        debug!(
            name: "claude.plan_mode_unasked",
            error = format!("{e:#}"),
            "Couldn't ask a CLI into plan mode, since it has gone"
        );
        return;
    }
    let (shared, output) = (shared.clone(), output.clone());
    // However long it takes, since a CLI that's starting runs the user's hooks first. A turn it starts meanwhile is
    // caught by `passed_on`.
    let span = shared.run.span();
    tokio::spawn(
        async move {
            if let Ok(Err(refusal)) = asked.answer.await
                && shared.entering_plan.swap(false, Ordering::SeqCst)
            {
                stop(&shared, &output, &refusal).await;
            }
        }
        .instrument(span),
    );
}

/// Its report of going into plan mode isn't passed on, since to the person it started there. A turn starting in any
/// other mode means it took a prompt first and may use a tool with full access, so it's stopped rather than passed on.
pub(super) async fn passed_on(shared: &Shared, output: &mpsc::Sender<AgentOutput>, event: &EventBody) -> bool {
    if let EventBody::AgentMode { mode, .. } = event {
        return !(shared.entering_plan.swap(false, Ordering::SeqCst) && mode.plan);
    }
    let EventBody::AgentInit { mode: started_in, .. } = event else { return true };
    if !shared.entering_plan.swap(false, Ordering::SeqCst) || started_in.is_some_and(|mode| mode.plan) {
        return true;
    }
    stop(shared, output, "it started on a prompt first").await;
    false
}

async fn stop(shared: &Shared, output: &mpsc::Sender<AgentOutput>, why: &str) {
    warn!(name: "claude.plan_mode_refused", why, "A CLI didn't go into plan mode, so it's being stopped");
    let message = format!("Claude didn't go into plan mode, so it was stopped: {why}");
    // Before it's stopped, so this comes before its exit.
    let notice = EventBody::Notice { level: NoticeLevel::Error, message, subagent: None };
    deliver(shared, output, AgentOutput::event(notice, None)).await;
    shared.run.terminate();
}
