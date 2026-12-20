use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::conversation::Start;
use protocol::event::EventBody;
use protocol::worker::AgentSpec;
use tokio::process::ChildStdin;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::{Instrument as _, warn};

use super::output::read_stdout;
use super::run_files::RunFiles;
use super::verified_launch::launch;
use super::{Shared, plan, write_to};
use crate::claude::login_check::Output;
use crate::claude::normalize::Normalizer;
use crate::claude::tool_servers::ToolServers;
use crate::stdio::{self, signal_of};
use crate::{AgentOptions, AgentOutput, DrainGrace};

#[expect(clippy::too_many_arguments, reason = "its one caller hands over the parts of the process it just started")]
pub(super) async fn supervise(
    bin: PathBuf,
    spec: AgentSpec,
    mode: ApprovalMode,
    mut options: AgentOptions,
    files: RunFiles,
    mut recovery: super::recovery::Recovery,
    mut child: process::GroupChild,
    mut stdout: Output,
    mut stderr: JoinSet<Vec<String>>,
    shared: Arc<Shared>,
    output: mpsc::Sender<AgentOutput>,
) {
    let (status, stderr_tail) = loop {
        let normalizer = Normalizer::launched_with(options.tools.as_ref());
        let recovered = matches!(spec.start, Start::Resume { .. }) && recovery.seed.is_some();
        let reading = read_stdout(stdout, normalizer, shared.clone(), output.clone(), recovered);
        let out_task = tokio::spawn(reading.in_current_span());
        let err_task = stderr;
        let status = child.wait().await;
        // No stop may signal a reaped PID while a replacement is being verified.
        shared.run.reaped();
        // Before draining, which can take seconds. A launch that hasn't opened may yet be retried,
        // and until that's decided, starting another process would be wrong.
        if shared.confirmed.load(Ordering::SeqCst) {
            shared.run.mark_gone();
        }
        stdio::drain(out_task, options.drain_grace).await;
        let stderr_tail = drain_errors(err_task, options.drain_grace).await;

        // The hub picks --session-id or --resume from its own records, which can disagree with the CLI's, as when a
        // launch crashed right after the CLI saved the conversation. The CLI then exits at once, and the other flag is
        // right.
        if shared.confirmed.load(Ordering::SeqCst) || shared.run.requested() {
            break (status, stderr_tail);
        }
        let resume = match recovery.correct(&spec, &options, &stderr_tail, &output).await {
            Ok(Some(resume)) => resume,
            Ok(None) => break (status, stderr_tail),
            Err(error) => break (status, vec![error.to_string()]),
        };
        forget_the_launch(&shared, &mut options);
        if let Some(tap) = &shared.tap {
            let (code, signal) = status.as_ref().map_or((None, None), |s| (s.code(), signal_of(*s)));
            tap.exited(code, signal, false);
        }
        // Verification is before prompt replay and can wait on the CLI. Stop cancels it, whose
        // startup guard kills the replacement group, even before it has become the current process.
        let replacement = tokio::select! {
            biased;
            () = shared.run.stop_asked() => break (status, stderr_tail),
            launched = launch(&bin, &spec, resume, &options, shared.tap.as_ref(), &output, &mut recovery) => launched,
        };
        let mut launched = match replacement {
            Ok(launched) => launched,
            Err(e) => {
                warn!(name: "claude.relaunch_failed", error = format!("{e:#}"), "Couldn't relaunch a CLI");
                break (status, vec![format!("{e:#}")]);
            }
        };
        if shared.run.requested() {
            drop(launched.group);
            let _ = launched.child.wait().await;
            break (status, stderr_tail);
        }
        shared.run.replaced(launched.record);
        launched.group.finished();
        child = launched.child;
        stdout = launched.stdout;
        stderr = launched.stderr;
        let mut stdin = shared.stdin.lock().await;
        *stdin = Some(launched.stdin);
        if shared.run.requested() {
            shared.run.terminate();
            continue;
        }
        replay(mode, &shared, &mut stdin, &output).await;
    };

    finish(&shared, files, &output, status, stderr_tail).await;
}

/// What the launch it replaces said, and what it was given since, which the next launches with.
fn forget_the_launch(shared: &Shared, options: &mut AgentOptions) {
    shared.held_output.lock().clear();
    shared.pending_controls.lock().clear();
    *shared.tool_servers.lock() = ToolServers::default();
    if let (Some(tools), Some(hubs)) = (&mut options.tools, shared.given.lock().relaunched()) {
        tools.hubs = hubs;
    }
    shared.context.lock().relaunched();
    shared.usage.lock().relaunched();
}

async fn replay(
    mode: ApprovalMode,
    shared: &Arc<Shared>,
    stdin: &mut Option<ChildStdin>,
    output: &mpsc::Sender<AgentOutput>,
) {
    plan::start_in(mode, shared, stdin, output).await;
    let prompts = shared.unconfirmed_prompts.lock().clone();
    for prompt in prompts {
        if shared.run.requested() {
            break;
        }
        if let Err(e) = write_to(shared.tap.as_ref(), stdin, &prompt).await {
            warn!(
                name: "claude.prompt_unreplayed",
                error = format!("{e:#}"),
                "Couldn't replay a prompt after relaunching"
            );
        }
    }
}

async fn finish(
    shared: &Shared,
    files: RunFiles,
    output: &mpsc::Sender<AgentOutput>,
    status: std::io::Result<ExitStatus>,
    stderr_tail: Vec<String>,
) {
    shared.run.mark_gone();
    shared.covering.stop();
    *shared.stdin.lock().await = None;
    shared.pending_controls.lock().clear();
    drop(files);
    let held: Vec<_> = shared.held_output.lock().drain(..).collect();
    for item in held {
        let _ = output.send(item).await;
    }
    // The CLI never took these, and nothing will now.
    let mut untaken: Vec<_> = shared.untaken.lock().drain().map(|(_, prompt)| prompt).collect();
    untaken.sort_unstable();
    for prompt in untaken {
        let _ = output.send(AgentOutput::event(EventBody::PromptDropped { prompt }, None)).await;
    }
    let (code, signal) = status.map_or((None, None), |s| (s.code(), signal_of(s)));
    let requested = shared.run.requested();
    if let Some(tap) = &shared.tap {
        tap.exited(code, signal, requested);
    }
    shared.context.lock().close();
    shared.usage.lock().close();
    shared.run.exit(code, signal, stderr_tail, requested).await;
}

/// Dropping the set aborts its reader, including when startup verification is cancelled.
pub(super) async fn drain_errors(mut tasks: JoinSet<Vec<String>>, DrainGrace(grace): DrainGrace) -> Vec<String> {
    match tokio::time::timeout(grace, tasks.join_next()).await {
        Ok(Some(Ok(tail))) => tail,
        _ => Vec::new(),
    }
}
