use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use parking_lot::Mutex;
use protocol::worker::AgentSpec;
use tokio::sync::mpsc;
use tracing::Instrument as _;

use super::compact::AskedToCompact;
use super::context::ContextWatch;
use super::covering::{Covering, Starting};
use super::run_files::RunFiles;
use super::running::{ClaudeProcess, Shared};
use super::{Tap, launch, plan, supervise};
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
    let files = RunFiles::of(&options);
    let mut recovery = super::recovery::Recovery::default();
    if let protocol::capability::conversation::Start::Handoff { history, .. } = &spec.start {
        recovery.seed = Some(super::history::seed(history, &spec.cwd)?);
    }
    let launched = launch(
        &bin,
        &spec,
        matches!(spec.start, protocol::capability::conversation::Start::Resume { .. }),
        &options,
        tap.as_ref(),
        &output,
        &mut recovery,
    )
    .await?;
    let shared = Arc::new(Shared {
        questions: options.questions.clone(),
        stdin: tokio::sync::Mutex::new(Some(launched.stdin)),
        // Its record goes with the run's other files, which a start cancelled before there's a run removes too.
        run: Run::new(launched.record, None, output.clone()),
        confirmed: AtomicBool::new(false),
        held_output: Mutex::new(Vec::new()),
        unconfirmed_prompts: Mutex::new(Vec::new()),
        untaken: Mutex::new(HashMap::new()),
        compacts: Mutex::new(AskedToCompact::default()),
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
    let mode = crate::registry::launch(&spec)?.mode;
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
