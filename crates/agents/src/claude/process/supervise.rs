use std::path::PathBuf;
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
use super::verified_launch::Launched;
use super::{Shared, plan, write_to};
use crate::claude::login_check::Output;
use crate::claude::normalize::Normalizer;
use crate::claude::tool_servers::ToolServers;
use crate::run::{self, Ended};
use crate::{AgentError, AgentOptions, AgentOutput, DrainGrace, stdio};

#[expect(clippy::too_many_arguments, reason = "its one caller hands over the parts of the process it just started")]
pub(super) async fn supervise(
    bin: PathBuf,
    spec: AgentSpec,
    mode: ApprovalMode,
    options: AgentOptions,
    files: RunFiles,
    recovery: super::recovery::Recovery,
    child: process::GroupChild,
    stdout: Output,
    stderr: JoinSet<Vec<String>>,
    shared: Arc<Shared>,
    output: mpsc::Sender<AgentOutput>,
) {
    let watching = watch(bin, spec, mode, options, files, recovery, child, stdout, stderr, shared.clone(), output);
    let watching = tokio::spawn(watching.in_current_span());
    shared.run.watched_by(watching).await;
}

/// Whether the CLI was seen to exit.
#[expect(clippy::too_many_arguments, reason = "it's given what its one caller is")]
async fn watch(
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
) -> bool {
    super::execution::report(&shared).await;
    let (ended, stderr_tail) = loop {
        let normalizer = Normalizer::launched_with(options.tools.as_ref());
        let recovered = matches!(spec.start, Start::Resume { .. }) && recovery.seed.is_some();
        let reading = read_stdout(stdout, normalizer, shared.clone(), output.clone(), recovered);
        let out_task = tokio::spawn(reading.in_current_span());
        let err_task = stderr;
        let status = child.wait().await;
        // No stop may signal a reaped PID while a replacement is being verified.
        shared.run.reaped();
        let ended = run::ended(status, child);
        // Before draining, which can take seconds. A launch that hasn't opened may yet be retried,
        // and until that's decided, starting another process would be wrong.
        if shared.confirmed.load(Ordering::SeqCst) {
            shared.run.mark_gone();
        }
        // Something the CLI started can hold both open, so they share one grace.
        let grace = options.drain_grace;
        let (_, stderr_tail) = tokio::join!(stdio::drain(out_task, grace), drain_errors(err_task, grace));
        // Another could open the conversation alongside one that may still be running.
        let Some((code, signal)) = ended else { break (None, stderr_tail) };

        // The hub picks --session-id or --resume from its own records, which can disagree with the CLI's, as when a
        // launch crashed right after the CLI saved the conversation. The CLI then exits at once, and the other flag is
        // right.
        if shared.confirmed.load(Ordering::SeqCst) || shared.run.requested() {
            break (ended, stderr_tail);
        }
        let resume = match recovery.correct(&spec, &stderr_tail, &output).await {
            Ok(Some(resume)) => resume,
            Ok(None) => break (ended, stderr_tail),
            Err(error) => break (ended, vec![error.to_string()]),
        };
        forget_the_launch(&shared, &mut options);
        if let Some(tap) = &shared.tap {
            tap.exited(code, signal, false);
        }
        if shared.run.requested() {
            break (ended, stderr_tail);
        }
        let replacement = Launched::start(&bin, &spec, resume, &options, shared.tap.as_ref(), &recovery);
        let launched = match verify_replacement(replacement, &shared, &options, ended).await {
            Ok(launched) => launched,
            Err(exit) => break exit,
        };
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

    finish(&shared, files, &output, ended, stderr_tail).await
}

/// Stop can cancel verification. Keep the replacement until we know what happened to it.
async fn verify_replacement(
    replacement: Result<Launched, AgentError>,
    shared: &Shared,
    options: &AgentOptions,
    previous: Option<Ended>,
) -> Result<Launched, (Option<Ended>, Vec<String>)> {
    let failed = |error: AgentError| {
        warn!(name: "claude.relaunch_failed", error = format!("{error:#}"), "Couldn't relaunch a CLI");
        vec![format!("{error:#}")]
    };
    let mut launched = replacement.map_err(|error| (previous, failed(error)))?;
    let checked = tokio::select! {
        biased;
        () = shared.run.stop_asked() => None,
        result = launched.verify(options) => Some(result),
    };
    if matches!(checked, Some(Ok(()))) && !shared.run.requested() {
        return Ok(launched);
    }
    drop(launched.group);
    let waited = launched.child.wait().await;
    let ended = run::ended(waited, launched.child);
    let tail = drain_errors(launched.stderr, options.drain_grace).await;
    Err((ended, checked.and_then(Result::err).map_or(tail, failed)))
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

/// Whether the CLI was seen to exit. If not, it may still take a prompt, so none is said to have been dropped.
async fn finish(
    shared: &Shared,
    files: RunFiles,
    output: &mpsc::Sender<AgentOutput>,
    ended: Option<Ended>,
    stderr_tail: Vec<String>,
) -> bool {
    shared.run.mark_gone();
    shared.covering.stop();
    *shared.stdin.lock().await = None;
    shared.pending_controls.lock().clear();
    // Whoever is giving a prompt or waiting on a cancel hears that nothing more will be said.
    shared.state.lock().handoff = None;
    shared.moved.send_replace(());
    drop(files);
    let held: Vec<_> = shared.held_output.lock().drain(..).collect();
    for item in held {
        let _ = output.send(item).await;
    }
    let Some((code, signal)) = ended else { return false };
    // The CLI never took these, and nothing will now.
    let untaken = shared.state.lock().compacts.untaken();
    for prompt in untaken {
        let _ = output.send(AgentOutput::event(EventBody::PromptDropped { prompt }, None)).await;
    }
    let requested = shared.run.requested();
    if let Some(tap) = &shared.tap {
        tap.exited(code, signal, requested);
    }
    shared.context.lock().close();
    shared.usage.lock().close();
    shared.run.exit(code, signal, stderr_tail, requested).await;
    true
}

/// Dropping the set aborts its reader, including when startup verification is cancelled.
pub(super) async fn drain_errors(mut tasks: JoinSet<Vec<String>>, DrainGrace(grace): DrainGrace) -> Vec<String> {
    match tokio::time::timeout(grace, tasks.join_next()).await {
        Ok(Some(Ok(tail))) => tail,
        _ => Vec::new(),
    }
}
