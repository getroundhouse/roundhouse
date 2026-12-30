use std::path::Path;

use protocol::attachment::AttachmentFile;
use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Settings, Speed};
use protocol::capability::{Control, Report};
use protocol::event::EventBody;
use protocol::model::{AgentKind, ClientMessageId, ModelName, RunId, Seq};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::AgentSpec;
use protocol::worker::executions::Intent;
use tokio::sync::mpsc;

use crate::{Activity, AgentError, AgentOutput, AgentProcess, ExecutionReport, HandoffOutcome};

/// A first run with a new conversation and no tools.
pub fn agent_spec(cwd: &Path, agent: AgentKind, settings: Settings) -> AgentSpec {
    AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        chat_id: "test".into(),
        run: RunId::new(1),
        agent,
        cwd: cwd.to_string_lossy().into_owned(),
        start: Start::New { conversation: None },
        settings,
        env: Vec::new(),
        tools_token: None,
        chat_questions: false,
        server_forms: true,
        login: None,
        repository: None,
        interaction: protocol::model::InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    }
}

pub fn handoff(id: impl Into<ClientMessageId>, prompt: Prompt<AttachmentFile>) -> crate::Handoff {
    crate::Handoff { id: id.into(), prompt, intent: Intent::Immediate, context: None }
}

pub fn prompt(id: &str) -> crate::Handoff {
    handoff(id, Prompt::new(id))
}

/// The model and settings the scripted Codex starts with.
pub fn codex_selection() -> ModelSelection {
    let model = ModelName::named("gpt-6-luna");
    ModelSelection { agent: AgentKind::Codex, model, effort: Effort::Low, speed: Speed::Standard }
}

pub fn codex_spec(cwd: &Path) -> AgentSpec {
    let ModelSelection { agent, model, effort, .. } = codex_selection();
    let settings = Settings { model: Some(model), effort: Some(effort), ..crate::codex::description().defaults(None) };
    agent_spec(cwd, agent, settings)
}

/// A shell script that records its PID and blocks until signalled. On macOS, cancelling during an
/// `exec` can leave the group visible to `kill` after reaping, so the shell waits on a pipe itself.
#[cfg(unix)]
pub fn wait_for_cancellation(pid_file: &std::path::Path) -> String {
    let pid = crate::conformance::quoted(pid_file);
    format!(
        r#"mkfifo {pid}.pipe || exit 1
printf '%s\n' "$$" > {pid}
read -r line < {pid}.pipe"#
    )
}

/// An agent whose process can exit while the worker still holds its handle and has yet to forward the exit.
#[derive(Default)]
pub struct Process {
    gone: std::sync::atomic::AtomicBool,
    cli: Option<crate::CliProcess>,
}

impl Process {
    pub fn with_cli(cli: crate::CliProcess) -> Self {
        Self { cli: Some(cli), ..Self::default() }
    }
}

#[async_trait::async_trait]
impl AgentProcess for Process {
    fn abandon(&self) {}

    fn capabilities(&self) -> protocol::capability::Capabilities {
        crate::claude::description().capabilities
    }

    async fn control(&self, _: &Control) -> Result<(), AgentError> {
        Err(AgentError::UnknownRequest("the stand-in takes no controls".into()))
    }

    async fn hand_off(&self, _: &crate::Handoff) -> Result<(), crate::NotHandedOff> {
        Err(crate::NotHandedOff::Unreadable)
    }

    fn cli(&self) -> Option<crate::CliProcess> {
        self.cli.clone()
    }

    fn is_gone(&self) -> bool {
        self.gone.load(std::sync::atomic::Ordering::SeqCst)
    }

    async fn stop(&self) -> bool {
        self.gone.store(true, std::sync::atomic::Ordering::SeqCst);
        true
    }
}

/// An agent that takes no prompts and doesn't exit the first time it's told to.
pub struct Stubborn {
    ignored: std::sync::atomic::AtomicBool,
    output: tokio::sync::mpsc::Sender<crate::AgentOutput>,
    told: std::sync::Arc<tokio::sync::Notify>,
    exits: Option<std::sync::Arc<tokio::sync::Notify>>,
}

impl Stubborn {
    /// `told` is notified each time it's told to exit.
    pub fn new(
        output: tokio::sync::mpsc::Sender<crate::AgentOutput>,
        told: std::sync::Arc<tokio::sync::Notify>,
    ) -> Self {
        Self { ignored: false.into(), output, told, exits: None }
    }

    /// It exits the first time after all, once `exits` is notified.
    #[must_use]
    pub fn exiting_on(self, exits: std::sync::Arc<tokio::sync::Notify>) -> Self {
        Self { exits: Some(exits), ..self }
    }
}

#[async_trait::async_trait]
impl AgentProcess for Stubborn {
    fn abandon(&self) {}

    fn capabilities(&self) -> protocol::capability::Capabilities {
        protocol::capability::Capabilities::default()
    }

    async fn control(&self, _: &Control) -> Result<(), AgentError> {
        Err(AgentError::NoAnswer)
    }

    async fn hand_off(&self, _: &crate::Handoff) -> Result<(), crate::NotHandedOff> {
        Err(crate::NotHandedOff::Unreadable)
    }

    fn cli(&self) -> Option<crate::CliProcess> {
        None
    }

    fn is_gone(&self) -> bool {
        false
    }

    async fn stop(&self) -> bool {
        self.told.notify_one();
        if !self.ignored.swap(true, std::sync::atomic::Ordering::SeqCst) {
            match &self.exits {
                Some(exits) => exits.notified().await,
                None => std::future::pending().await,
            }
        }
        let exited =
            crate::AgentOutput::Exited { code: None, signal: Some(9), stderr_tail: Vec::new(), requested: true };
        let _ = self.output.send(exited).await;
        true
    }
}

/// Whether `future` has to wait for something when it's first polled.
pub async fn waits(future: impl Future) -> bool {
    tokio::select! {
        biased;
        _ = future => false,
        () = std::future::ready(()) => true,
    }
}

/// What a chat asks of its agent, as its worker gives it. A control goes through the run's claims too.
#[async_trait::async_trait]
pub trait Asking {
    async fn prompt(&self, seq: Seq, prompt: &Prompt<AttachmentFile>) -> Result<(), AgentError>;
    async fn cancel(&self) -> Result<(), AgentError>;
    async fn compact(&self, asked: Seq, keeping: Option<&str>) -> Result<(), AgentError>;
}

#[async_trait::async_trait]
impl<T: AgentProcess + ?Sized> Asking for T {
    async fn prompt(&self, seq: Seq, prompt: &Prompt<AttachmentFile>) -> Result<(), AgentError> {
        let handoff = handoff(seq.to_string(), prompt.clone());
        self.hand_off(&handoff).await.map_err(|why| AgentError::Failed(why.to_string()))
    }

    async fn cancel(&self) -> Result<(), AgentError> {
        self.control(&Control::Cancel).await
    }

    async fn compact(&self, asked: Seq, keeping: Option<&str>) -> Result<(), AgentError> {
        self.control(&Control::Compact { asked, keeping: keeping.map(str::to_string) }).await
    }
}

fn in_words(output: &AgentOutput, launched: &ModelSelection) -> Option<String> {
    let state = |phase: &str, activity: Option<&Activity>, takes_input: bool, selection: &ModelSelection| {
        let doing = match activity {
            Some(Activity::Working) => " working",
            Some(Activity::WaitingApproval) => " asking",
            None => "",
        };
        let ready = if takes_input { "ready" } else { "not ready" };
        let ModelSelection { model, effort, .. } = selection;
        let set = if selection == launched { String::new() } else { format!(", {} at {effort:?}", model.as_str()) };
        format!("{phase}{doing}, {ready}{set}")
    };
    Some(match output {
        AgentOutput::Execution(ExecutionReport::Begin { activity, takes_input, selection }) => {
            state("begin", Some(activity), *takes_input, selection)
        }
        AgentOutput::Execution(ExecutionReport::During { activity, takes_input, selection }) => {
            state("during", Some(activity), *takes_input, selection)
        }
        AgentOutput::Execution(ExecutionReport::Between { takes_input, selection }) => {
            state("idle", None, *takes_input, selection)
        }
        AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome }) => match outcome {
            HandoffOutcome::Accepted => format!("{prompt} accepted"),
            HandoffOutcome::Blocked => format!("{prompt} blocked"),
            HandoffOutcome::Rejected { why } => format!("{prompt} rejected: {why}"),
            HandoffOutcome::Unknown { .. } => format!("{prompt} unknown"),
        },
        AgentOutput::Event { body: EventBody::TurnEnded { outcome, models, .. }, .. } => {
            let models: Vec<_> = models.iter().map(ModelName::as_str).collect();
            let on = if models.is_empty() { "" } else { " on " };
            format!("turn ended: {outcome:?}{on}{}", models.join(", "))
        }
        AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, .. }
            if matches!(kind.as_str(), "test/said" | "test/ready") =>
        {
            kind.clone()
        }
        AgentOutput::Report(Report::Goal { goal }) => {
            goal.as_ref().map_or("no goal".into(), |goal| format!("goal {:?}", goal.status))
        }
        AgentOutput::Exited { .. } => "exited".into(),
        AgentOutput::Event { .. } | AgentOutput::Delta(_) | AgentOutput::Retrying(_) | AgentOutput::Report(_) => {
            return None;
        }
    })
}

/// What `output` reports of its execution up to and including `last`, in words. A selection other than `launched` is
/// said too.
pub async fn heard(output: &mut mpsc::Receiver<AgentOutput>, launched: &ModelSelection, last: &str) -> Vec<String> {
    let mut said = Vec::new();
    while said.last().is_none_or(|said| said != last) {
        let next = waiting::task::for_signal(format!("{last:?} after {said:?}"), output.recv()).await;
        let Some(next) = next else { panic!("the output ended before {last:?}, after {said:?}") };
        said.extend(in_words(&next, launched));
    }
    said
}

#[cfg(test)]
pub(crate) fn attachment_file(
    dir: &tempfile::TempDir,
    name: &str,
    media_type: protocol::attachment::MediaType,
    bytes: &[u8],
) -> AttachmentFile {
    use protocol::attachment::Attachment;
    use protocol::model::AttachmentId;

    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let size_bytes = u64::try_from(bytes.len()).unwrap();
    let attachment = Attachment { id: AttachmentId::from(name), name: name.to_string(), media_type, size_bytes };
    AttachmentFile { attachment, path: path.to_string_lossy().into_owned() }
}
