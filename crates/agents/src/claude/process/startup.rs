use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use parking_lot::Mutex;
use protocol::capability::conversation::Start;
use protocol::worker::AgentSpec;
use tokio::sync::{mpsc, watch};
use tracing::Instrument as _;

use super::context::ContextWatch;
use super::covering::{Covering, Starting};
use super::execution::Conversation;
use super::run_files::RunFiles;
use super::running::{ClaudeProcess, Shared};
use super::{Tap, launch, plan, supervise};
use crate::execution::Reporter;
use crate::limits::UsageWatch;
use crate::run::Run;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess};

pub(super) async fn begin(
    bin: PathBuf,
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
    tap: Option<Tap>,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    let (mut files, mut recovery) = (RunFiles::of(&options), super::recovery::Recovery::default());
    if let Start::Handoff { history, .. } = &spec.start {
        recovery.seed = Some(super::history::seed(history, &spec.cwd)?);
    }
    let resume = matches!(spec.start, Start::Resume { .. });
    let launched = launch(&bin, &spec, resume, &options, tap.as_ref(), &output, &mut recovery).await?;
    let settings = crate::registry::launch(&spec)?;
    let mode = settings.mode;
    // A supervisor can panic. Leave the record for cleanup unless the run observes an exit.
    let record = files.take_record();
    let shared = Arc::new(Shared {
        questions: options.questions.clone(),
        stdin: tokio::sync::Mutex::new(Some(launched.stdin)),
        run: Run::new(launched.record, record, output.clone(), options.gone.clone()),
        confirmed: AtomicBool::new(false),
        held_output: Mutex::new(Vec::new()),
        unconfirmed_prompts: Mutex::new(Vec::new()),
        state: Mutex::new(Conversation::new(settings)),
        moved: watch::Sender::default(),
        execution: Reporter::default(),
        controls: tokio::sync::Mutex::new(()),
        waiting: Mutex::new(HashMap::new()),
        pending_controls: Mutex::new(HashMap::new()),
        tool_servers: Mutex::default(),
        given: Mutex::new(super::given::Given::launched_with(options.tools.as_ref())),
        context: Mutex::new(ContextWatch::default()),
        usage: Mutex::new(UsageWatch::default()),
        entering_plan: AtomicBool::new(false),
        tap,
        covering: Covering::new(
            Starting { bin: bin.clone(), login: options.login.clone(), environment: options.environment.clone() },
            spec.interaction,
            &output,
        ),
    });
    plan::start_in(mode, &shared, &mut *shared.stdin.lock().await, &output).await;
    // Until the supervisor takes over, cancelling a write to the CLI must still stop its whole group.
    launched.group.finished();
    tokio::spawn(
        supervise(
            bin,
            spec,
            mode,
            options,
            files,
            recovery,
            launched.child,
            launched.stdout,
            launched.stderr,
            shared.clone(),
            output,
        )
        .in_current_span(),
    );
    Ok(Arc::new(ClaudeProcess { shared }))
}
