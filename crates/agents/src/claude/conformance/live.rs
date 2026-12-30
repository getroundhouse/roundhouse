use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use protocol::event::EventBody;
use protocol::model::{AgentConversationId, RunId};
use tokio::sync::mpsc;

use super::messages::ScriptedModel;
use super::{MODEL, fixture, project_folder, scripts, spec};
use crate::conformance::capture::{Entry, Tap};
use crate::conformance::driver::{Driver, Launcher};
use crate::conformance::launching;
use crate::conformance::scenario::{Against, Failed, Scenario};
use crate::conformance::scenarios::RESUME;
use crate::conformance::trial::{Live, Played, Report, Trial};
use crate::{AgentOptions, AgentOutput, AgentProcess};

/// The scripted model answers at once, so this is only the CLI's own work, such as starting.
const SCRIPTED_PATIENCE: Duration = Duration::from_secs(30);
/// The real model can take minutes, as it plans.
const REAL_PATIENCE: Duration = Duration::from_secs(180);

pub(crate) async fn live(scenario: &'static Scenario, against: Against, options: &AgentOptions) -> Live {
    let started = Instant::now();
    let played = Played::Live(against);
    let (scratch, model, bin) = match prepare(scenario, against, options).await {
        Ok(prepared) => prepared,
        Err(why) => {
            let report = Report::of(scenario, played, &Trial::default(), Err(Failed(why)), Vec::new(), started);
            return Live { report, fixture: None, requests: Vec::new() };
        }
    };
    let token = options.login.is_some();
    let (tap, mut entries) = Tap::new();
    let session = uuid::Uuid::new_v4().to_string();
    let real_cli = RealCli {
        scenario,
        bin,
        env: env(&scratch, model.as_ref(), token),
        work: scratch.work(),
        options: options.clone(),
        session: AgentConversationId::from(session),
        tap,
        against,
    };
    let mut driver = Driver::new(Box::new(real_cli));
    let steps = (scenario.steps)(&mut driver).await;
    let (trial, stopped) = driver.finish().await;
    let mut captured = Vec::new();
    while let Ok(entry) = entries.try_recv() {
        captured.push(entry);
    }
    let models = trial.models();
    let only_the_chats = if !models.is_empty() && models.iter().all(|model| **model == MODEL) {
        Ok(())
    } else {
        Err(format!("they came from {models:?}, and the chat runs {MODEL:?}"))
    };
    let mut also = vec![("each reply came from the model the chat runs", only_the_chats)];
    if against == Against::ScriptedModel && scenario.name == RESUME.name {
        also.push(("the CLI used a fresh approval ID after resuming", approval_ids(&trial)));
    }
    let report = Report::of(scenario, played, &trial, steps.and(stopped), also, started);
    let fixture =
        (against == Against::ScriptedModel).then(|| fixture::fixture(&captured, scratch.named(), &scratch.plans()));
    if let Some(home) = options.binary.home.as_deref().filter(|_| against == Against::RealModel && !token) {
        forget(home, &scratch.work(), &captured);
    }
    Live { report, fixture, requests: model.map_or_default(|model| model.requests()) }
}

// A delayed answer identifies the request by chat and approval ID, even after the CLI restarts.
fn approval_ids(trial: &Trial) -> Result<(), String> {
    let requests: Vec<_> = trial
        .seen
        .iter()
        .filter_map(|seen| {
            let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, .. }, .. } = &seen.output else {
                return None;
            };
            Some((seen.run, approval_id))
        })
        .collect();
    let [(first, before), (second, after)] = requests.as_slice() else {
        return Err(format!("expected one approval per process, got {requests:?}"));
    };
    if first == second || before.as_str().is_empty() || after.as_str().is_empty() || before == after {
        return Err(format!("expected a distinct approval ID from each process, got {requests:?}"));
    }
    Ok(())
}

async fn prepare(
    scenario: &'static Scenario,
    against: Against,
    options: &AgentOptions,
) -> Result<(Scratch, Option<ScriptedModel>, PathBuf), String> {
    let cli = crate::claude::process::resolve_binary(&options.binary).ok_or("Claude CLI not found")?;
    let scratch = Scratch::make().map_err(|e| format!("making the scratch project: {e}"))?;
    match against {
        Against::ScriptedModel => {
            let script = scripts::script(scenario).ok_or("the scenario has no script for Claude's scripted model")?;
            let model = ScriptedModel::start(script).await.map_err(|e| format!("starting the scripted model: {e}"))?;
            Ok((scratch, Some(model), cli))
        }
        Against::RealModel => Ok((scratch, None, cli)),
    }
}

const SCRATCH: &str = "/scratch";

/// Outside every checkout, so the CLI finds no repository's instructions or settings but the scratch project's.
struct Scratch {
    dir: tempfile::TempDir,
}

impl Scratch {
    fn make() -> std::io::Result<Scratch> {
        let dir = tempfile::Builder::new().prefix("claude-conformance-").tempdir()?;
        let scratch = Scratch { dir };
        std::fs::create_dir_all(scratch.config())?;
        std::fs::create_dir(scratch.work())?;
        std::fs::write(scratch.work().join("README.md"), "A scratch project.\n")?;
        let git = process::testing::git_in(&scratch.work()).args(["init", "-q"]).status()?;
        if !git.success() {
            return Err(std::io::Error::other("git init failed"));
        }
        Ok(scratch)
    }

    fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// Each way the CLI may write the directory, which differs every trial, with the name a fixture gives it. That's
    /// as given and as the OS resolves it, such as macOS's `/private/var` for `/var`, and as a project's folder name.
    fn named(&self) -> Vec<(String, String)> {
        Self::as_given_and_resolved(self.dir.path())
            .iter()
            .flat_map(|path| {
                let path = path.to_string_lossy().into_owned();
                [(project_folder(&path), project_folder(SCRATCH)), (path, SCRATCH.to_string())]
            })
            .collect()
    }

    fn config(&self) -> PathBuf {
        self.home().join(".claude")
    }

    fn plans(&self) -> Vec<PathBuf> {
        Self::as_given_and_resolved(&self.config()).iter().map(|config| config.join("plans")).collect()
    }

    fn as_given_and_resolved(path: &Path) -> [PathBuf; 2] {
        let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        [resolved, path.to_path_buf()]
    }
}

fn env(scratch: &Scratch, model: Option<&ScriptedModel>, own_home: bool) -> Vec<(String, String)> {
    let mut env = vec![
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(), "1".to_string()),
        ("DISABLE_AUTOUPDATER".into(), "1".to_string()),
        ("TZ".into(), "UTC".to_string()),
    ];
    if model.is_some() || own_home {
        env.extend(crate::conformance::scratch_home(&scratch.home()));
        env.push(("CLAUDE_CONFIG_DIR".into(), scratch.config().display().to_string()));
    }
    if let Some(model) = model {
        env.extend([
            ("ANTHROPIC_BASE_URL".into(), model.url().to_string()),
            ("ANTHROPIC_API_KEY".into(), "sk-ant-scripted-not-a-real-key".to_string()),
        ]);
    }
    env
}

/// The CLI names a conversation's folder by the project's path, shortened when it's long, so this matches its tail.
fn forget(home: &Path, work: &Path, captured: &[Entry]) {
    let claude = home.join(".claude");
    let resolved = work.canonicalize().unwrap_or_else(|_| work.to_path_buf());
    let named = project_folder(&resolved.to_string_lossy());
    let tail = &named[named.len().saturating_sub(40)..];
    // Best effort: what's left is only files the person can delete themselves.
    for entry in std::fs::read_dir(claude.join("projects")).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().contains(tail) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let plans = claude.join("plans");
    let text = serde_json::to_string(captured).unwrap_or_default();
    for name in fixture::plan_files(&text, &format!("{}/", plans.display())) {
        let _ = std::fs::remove_file(plans.join(name));
    }
}

struct RealCli {
    scenario: &'static Scenario,
    bin: PathBuf,
    env: Vec<(String, String)>,
    work: PathBuf,
    options: AgentOptions,
    session: AgentConversationId,
    tap: Tap,
    against: Against,
}

#[async_trait]
impl Launcher for RealCli {
    async fn launch(
        &mut self,
        run: RunId,
        resume: bool,
        output: mpsc::Sender<AgentOutput>,
    ) -> Result<Arc<dyn AgentProcess>, Failed> {
        let spec = spec(self.scenario, run, &self.work, &self.session, resume, self.env.clone())?;
        let options = launching(&self.options);
        let spawned = crate::claude::spawn_tapped(self.bin.clone(), spec, output, options, self.tap.clone()).await;
        spawned.map_err(|e| Failed(format!("launching the CLI: {e}")))
    }

    async fn made(&mut self, name: &str) -> Result<(), Failed> {
        let path = self.work.join(name);
        if !waiting::task::up_to(self.patience(), || path.exists()).await {
            return Err(Failed(format!("timed out waiting for the agent to make {name}")));
        }
        self.tap.note(Entry::Saw(name.to_string()));
        Ok(())
    }

    fn patience(&self) -> Duration {
        match self.against {
            Against::ScriptedModel => SCRIPTED_PATIENCE,
            Against::RealModel => REAL_PATIENCE,
        }
    }
}
