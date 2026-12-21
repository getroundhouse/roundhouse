use std::path::Path;
use std::sync::Arc;

use protocol::attachment::NewAttachment;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::{Effort, ModelCatalog, Settings, Speed};
use protocol::model::{AgentAccount, AgentDescription, AgentKind, ModelName, ModelService, Title};
use protocol::prompt::Prompt;
use protocol::worker::AgentSpec;
use tokio::sync::mpsc;

use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess, antigravity, claude, codex};

/// Result of probing an agent CLI's credentials and model catalog before starting a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentPreflight {
    /// The agent has usable credentials (either the supplied hub login or the machine's ambient login).
    Ready {
        catalog: ModelCatalog,
        /// The machine's ambient account identity when no hub login was supplied.
        account: Option<AgentAccount>,
    },
    /// No ambient credentials are configured on the worker's machine.
    NotLoggedIn,
}

/// How the hub obtains the model catalog for an agent kind (adapter-internal, never on the wire).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    /// Fixed list shipped with this build.
    Static(ModelCatalog),
    /// Discovered via a direct API (when the login uses it) or an ephemeral preflight worker.
    Discoverable { direct: Option<ModelService> },
}

pub fn descriptions() -> Vec<AgentDescription> {
    vec![claude::description(), codex::description(), antigravity::description()]
}

pub fn model_source(kind: AgentKind) -> Option<ModelSource> {
    match kind {
        AgentKind::Codex => Some(ModelSource::Discoverable { direct: Some(ModelService::OpenAi) }),
        AgentKind::Claude | AgentKind::Antigravity => Some(ModelSource::Discoverable { direct: None }),
        AgentKind::Unknown => None,
    }
}

pub fn static_models(kind: AgentKind) -> Option<ModelCatalog> {
    match model_source(kind)? {
        ModelSource::Static(catalog) => Some(catalog),
        ModelSource::Discoverable { .. } => None,
    }
}

pub fn supports_model_discovery(kind: AgentKind) -> bool {
    matches!(model_source(kind), Some(ModelSource::Discoverable { .. }))
}

/// The publisher's packages pinned by this build of the adapter.
pub fn package_manifest(agent: AgentKind) -> Option<&'static str> {
    match agent {
        AgentKind::Claude => Some(include_str!("claude/package.json")),
        AgentKind::Codex => Some(include_str!("codex/package.json")),
        AgentKind::Antigravity => Some(include_str!("antigravity/package.json")),
        AgentKind::Unknown => None,
    }
}

pub async fn spawn(
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    let claims = described(spec.agent)?.capabilities;
    if !spec.start.allowed(&claims) || !spec.settings.allowed(&claims) {
        return Err(AgentError::Refused("The agent does not offer these launch settings".into()));
    }
    match spec.agent {
        AgentKind::Claude => claude::spawn(spec, output, options).await,
        AgentKind::Codex => codex::spawn(spec, output, options).await,
        AgentKind::Antigravity => antigravity::spawn(spec, output, options).await,
        AgentKind::Unknown => Err(AgentError::UnknownKind),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Launch {
    pub(crate) model: ModelName,
    pub(crate) mode: ApprovalMode,
    pub(crate) effort: Effort,
    pub(crate) speed: Speed,
}

/// Where `spec` leaves out the mode or effort, as a one-off call does, it's what its kind's claims start a chat with. A
/// mode or an effort this build doesn't know is refused, since the adapter couldn't tell its agent. The hub has checked
/// that the kind offers the mode.
pub(crate) fn launch(spec: &AgentSpec) -> Result<Launch, AgentError> {
    launching(&described(spec.agent)?, static_models(spec.agent).as_ref(), &spec.settings)
}

/// Maps an effort choice to the string passed to a CLI (`Ok(None)` when the model has no effort control,
/// `Err(AgentError::UnknownEffort)` for `Persistent` / `Unknown`).
pub(crate) fn effort_name(effort: &Effort) -> Result<Option<&str>, AgentError> {
    match effort {
        Effort::Unset => Ok(None),
        Effort::Low
        | Effort::Medium
        | Effort::High
        | Effort::Xhigh
        | Effort::Max
        | Effort::Ultra
        | Effort::None
        | Effort::Minimal
        | Effort::Named(_) => effort.as_str().map(Some).ok_or(AgentError::UnknownEffort),
        Effort::Persistent | Effort::Unknown => Err(AgentError::UnknownEffort),
    }
}

/// The launch for a connection to `kind`'s CLI on `model` that starts no conversation.
pub(crate) fn on(kind: AgentKind, model: ModelName) -> Result<Launch, AgentError> {
    launching(&described(kind)?, static_models(kind).as_ref(), &Settings { model: Some(model), ..Settings::default() })
}

fn launching(
    description: &AgentDescription,
    models: Option<&ModelCatalog>,
    settings: &Settings,
) -> Result<Launch, AgentError> {
    let model = settings.model.clone().ok_or_else(|| AgentError::Refused("A launch names its model".into()))?;
    let mode = settings.mode.or_else(|| description.default_mode());
    let mode = mode.filter(|mode| mode.is_known()).ok_or(AgentError::UnknownMode)?;
    let effort = settings
        .effort
        .clone()
        .unwrap_or_else(|| models.map_or(Effort::Unset, |catalog| catalog.effort_for_choice(&model, None)));
    Ok(Launch {
        speed: settings.speed.clone().unwrap_or_default(),
        effort: effort.known().ok_or(AgentError::UnknownEffort)?,
        model,
        mode,
    })
}

fn described(kind: AgentKind) -> Result<AgentDescription, AgentError> {
    descriptions().into_iter().find(|description| description.kind == kind).ok_or(AgentError::UnknownKind)
}

pub async fn account(kind: AgentKind, options: &AgentOptions, scratch_dir: &Path) -> Result<AgentAccount, AgentError> {
    match kind {
        AgentKind::Claude => claude::account(options, scratch_dir).await,
        AgentKind::Codex => codex::account(options, scratch_dir).await,
        AgentKind::Antigravity => antigravity::account(options, scratch_dir).await,
        AgentKind::Unknown => Err(AgentError::UnknownKind),
    }
}

/// Probes `kind`'s credentials and offered models in `cwd` (typically an empty scratch directory).
pub async fn preflight(kind: AgentKind, options: &AgentOptions, cwd: &Path) -> Result<AgentPreflight, AgentError> {
    match kind {
        AgentKind::Claude => claude::preflight(options, cwd).await,
        AgentKind::Codex => codex::preflight(options, cwd).await,
        AgentKind::Antigravity => antigravity::preflight(options, cwd).await,
        AgentKind::Unknown => Err(AgentError::UnknownKind),
    }
}

/// Like [`preflight`], stopping early when `stop` resolves and awaiting CLI process exit before returning.
pub async fn preflight_until<T>(
    kind: AgentKind,
    options: &AgentOptions,
    cwd: &Path,
    stop: impl std::future::Future<Output = T>,
) -> Result<Result<AgentPreflight, AgentError>, T> {
    match kind {
        AgentKind::Claude => claude::preflight_until(options, cwd, stop).await,
        AgentKind::Codex => codex::preflight_until(options, cwd, stop).await,
        AgentKind::Antigravity => antigravity::preflight_until(options, cwd, stop).await,
        AgentKind::Unknown => Ok(Err(AgentError::UnknownKind)),
    }
}

/// The one-off call runs in an empty directory made inside `scratch_dir`.
pub async fn title_for(
    kind: AgentKind,
    prompt: &Prompt<NewAttachment>,
    options: &AgentOptions,
    scratch_dir: &Path,
) -> Result<Title, AgentError> {
    match kind {
        AgentKind::Claude => claude::title_for(prompt, options, scratch_dir).await,
        AgentKind::Codex => codex::title_for(prompt, options, scratch_dir).await,
        AgentKind::Antigravity => antigravity::title_for(prompt, options, scratch_dir).await,
        AgentKind::Unknown => Err(AgentError::UnknownKind),
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::approvals::{ApprovalMode, Unasked};
    use protocol::capability::conversation::Start;
    use protocol::capability::settings::{Effort, Settings};
    use protocol::model::{AgentKind, AgentSignIn, ModelName, ModelService, RunId};
    use protocol::worker::AgentSpec;

    use super::ModelSource;

    fn launching(settings: Settings) -> AgentSpec {
        AgentSpec {
            cli_source: protocol::model::CliSource::Managed,
            session_id: "s".into(),
            run: RunId::new(1),
            agent: AgentKind::Claude,
            cwd: "/w".into(),
            start: Start::New { conversation: None },
            settings,
            env: Vec::new(),
            tools_token: None,
            chat_questions: false,
            login: None,
            repository: None,
            interaction: protocol::model::InteractionMode::Typing,
            browser: false,
            computer: false,
            codex_apps: false,
        }
    }

    #[test]
    fn a_launch_runs_with_its_model_and_what_it_names_or_the_kinds() {
        let opus = ModelName::named("opus");
        let claude = super::descriptions().into_iter().find(|d| d.kind == AgentKind::Claude).unwrap();
        let modes = claude.capabilities.approvals.modes.clone().unwrap();
        let planning = modes.others[0];
        let named = Settings {
            model: Some(opus.clone()),
            mode: Some(planning),
            effort: Some(Effort::Max),
            ..Settings::default()
        };

        let launch = super::launch(&launching(named.clone())).unwrap();
        assert_eq!((launch.model, launch.mode, launch.effort), (opus.clone(), planning, Effort::Max));
        let only_a_model = super::launch(&launching(Settings { model: Some(opus), ..Settings::default() })).unwrap();
        assert_eq!((only_a_model.mode, only_a_model.effort), (modes.default, Effort::Unset));
        let unnamed = Settings { effort: Some(Effort::Persistent), ..named.clone() };
        assert_eq!(super::launch(&launching(unnamed)).unwrap().effort, Effort::Persistent, "one it has no level for");

        assert!(super::launch(&launching(Settings { model: None, ..named.clone() })).is_err(), "no model");
        assert!(super::launch(&launching(Settings { effort: Some(Effort::Unknown), ..named.clone() })).is_err());
        let newer = ApprovalMode { unasked: Unasked::Unknown, ..modes.default };
        assert!(super::launch(&launching(Settings { mode: Some(newer), ..named })).is_err(), "a newer mode");
    }

    #[test]
    fn every_kind_claims_only_what_it_can_be_held_to() {
        for description in super::descriptions() {
            let claims = description.capabilities;
            assert_eq!(claims.unmet_needs(), [], "{:?}", description.kind);
        }
    }

    #[test]
    fn a_kind_declares_its_model_source_and_valid_defaults() {
        for agent in super::descriptions() {
            assert!(agent.capabilities.settings.models.is_some(), "{:?} claims models", agent.kind);
            let source = super::model_source(agent.kind).unwrap();
            match agent.kind {
                AgentKind::Codex => {
                    assert_eq!(agent.sign_in, Some(AgentSignIn::ChatGpt));
                    assert_eq!(source, ModelSource::Discoverable { direct: Some(ModelService::OpenAi) });
                }
                AgentKind::Claude | AgentKind::Antigravity => {
                    assert_eq!(agent.sign_in, None);
                    assert_eq!(source, ModelSource::Discoverable { direct: None });
                }
                AgentKind::Unknown => panic!("unexpected unknown agent"),
            }
            match source {
                ModelSource::Discoverable { .. } => {
                    let defaults = agent.defaults(None);
                    assert_eq!((defaults.model, defaults.effort), (None, None), "{:?} names none", agent.kind);
                    assert!(defaults.mode.is_some_and(ApprovalMode::is_known), "{:?}'s mode", agent.kind);
                }
                ModelSource::Static(models) => {
                    let defaults = agent.defaults(Some(&models));
                    let model = defaults.model.unwrap();
                    assert!(models.label(&model).is_some(), "{:?}'s model", agent.kind);
                    assert!(
                        models.efforts_for(&model).contains(&defaults.effort.unwrap()),
                        "{:?}'s effort",
                        agent.kind
                    );
                    assert!(defaults.mode.is_some_and(ApprovalMode::is_known), "{:?}'s mode", agent.kind);
                }
            }
        }
    }
}
