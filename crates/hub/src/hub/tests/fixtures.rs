use std::path::Path;
use std::sync::Arc;

use github::{Github, GithubConfig};
use protocol::Build;
use protocol::capability::Capabilities;
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::HubStart;
use protocol::client::aws::{AwsClient, SaveAwsRole};
use protocol::client::machines::SaveResult;
use protocol::model::{AgentDescription, AgentKind, AwsRole, LoginDescription, ProjectId, Rev, RunId};
use protocol::tail::{DeltaChange, StreamDelta, Tail};
use providers::Provider;
use providers::local::{LocalConfig, LocalProvider};
use test_worker::WorkerHandle;

use super::super::stand_in_workers::hub_with_stand_in_workers;
use super::super::{AgentOffer, Hub, HubDirs};
use crate::incoming::{Endpoints, InMemoryDial, Incoming};
use crate::provider_link::ProgramProvider;
use crate::provider_set::ProviderSet;
use crate::store::Store;
use crate::store::tests::{open_in, store_with_session};
use crate::timers::Timers;
use crate::worker_link::WorkerLink;

/// A chat nobody has chosen for runs on Sonnet at High, so a test can tell what the description gave it. Its token
/// lasts [`A_TOKEN_LASTS_MS`].
pub(crate) fn described() -> AgentDescription {
    AgentDescription {
        sign_in: None,
        capabilities: claimed(),
        kind: AgentKind::Claude,
        name: "Claude".to_string(),
        managed_version: None,
        usage_heading: "Claude usage".to_string(),
        login: Some(LoginDescription {
            made_with: "claude make-a-token".to_string(),
            lasts_ms: Some(A_TOKEN_LASTS_MS),
        }),
    }
}

pub(crate) fn described_models() -> ModelCatalog {
    let sonnet =
        protocol::fixtures::offer("sonnet", "Sonnet", &[Effort::Low, Effort::Medium, Effort::High], Effort::High);
    ModelCatalog { offered: vec![sonnet], default_model: None }
}

pub(crate) fn offered_agent(description: AgentDescription) -> AgentOffer {
    AgentOffer::static_models(description, described_models())
}

fn default_offers() -> Vec<AgentOffer> {
    vec![offered_agent(described())]
}

pub(crate) fn claimed() -> Capabilities {
    use protocol::capability::{Claimed, approvals, context, settings};
    let modes = protocol::fixtures::modes();
    let compaction = context::Compaction { keeping: context::Keeping::Read };
    Capabilities {
        approvals: approvals::Claims { modes: Some(modes), ..approvals::Claims::default() },
        settings: settings::Claims {
            models: Some(Claimed {}),
            effort: Some(Claimed {}),
            ..settings::Claims::default()
        },
        context: context::Claims { compaction: Some(compaction), ..context::Claims::default() },
        ..Capabilities::default()
    }
}

/// How long a token lasts as the hub's tests describe Claude, a day, which no real CLI's is.
pub(crate) const A_TOKEN_LASTS_MS: i64 = 24 * 60 * 60 * 1000;

/// Has `w` and its session `s`, with nothing sent in it. It never starts a worker, so it can't make a workspace.
pub(crate) fn hub_in(dir: &Path) -> Arc<Hub> {
    hub_describing(dir, vec![described()])
}

/// Returns once `w` has a stand-in for its worker, with the hub's link to it.
pub(crate) async fn hub_with_a_worker(dir: &Path) -> (Arc<Hub>, Arc<WorkerLink>, WorkerHandle) {
    let (hub, asked) = hub_with_stand_in_workers(dir);
    let w = "w".into();
    let link = hub.ensure_worker(&w).await.expect("a stand-in starts");
    (hub, link, asked.worker(&w))
}

pub(crate) fn aws_role(name: &str) -> AwsRole {
    AwsRole {
        arn: format!("arn:aws:iam::123456789012:role/{name}"),
        region: "us-west-2".to_owned().try_into().unwrap(),
    }
}

/// As a client does that last read the project at `expected`, or just now.
pub(crate) async fn save_aws_role(
    hub: &Arc<Hub>,
    project: &str,
    expected: Option<Rev>,
    role: Option<AwsRole>,
) -> SaveResult {
    let project = ProjectId::from(project);
    let expected = expected.unwrap_or_else(|| hub.store().get_project(&project).unwrap().rev);
    let client = AwsClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    client.save_role(SaveAwsRole { project, expected, role }).await.unwrap()
}

/// A hub on a machine Chrome for Testing has no build for, which runs no browser.
pub(crate) fn hub_running_no_browser(dir: &Path) -> Arc<Hub> {
    let (github, dirs) =
        (Github::new(GithubConfig::at(NO_GITHUB.to_string())), HubDirs { browser: None, ..HubDirs::in_dir(dir) });
    Arc::new(hub_on(store_with_session(dir), dirs, local(dir), default_offers(), github, &Timers::DEFAULT, &[]))
}

pub(crate) fn hub_describing(dir: &Path, agents: Vec<AgentDescription>) -> Arc<Hub> {
    hub_offering(dir, agents.into_iter().map(offered_agent).collect())
}

pub(crate) fn hub_offering(dir: &Path, agents: Vec<AgentOffer>) -> Arc<Hub> {
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    Arc::new(hub_on(store_with_session(dir), HubDirs::in_dir(dir), local(dir), agents, github, &Timers::DEFAULT, &[]))
}

pub(crate) fn hub_in_again(dir: &Path) -> Arc<Hub> {
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    Arc::new(hub_on(open_in(dir), HubDirs::in_dir(dir), local(dir), default_offers(), github, &Timers::DEFAULT, &[]))
}

/// Asks after a sign-in's token as often as a test's hub does, since a test that calls a stand-in can't pause tokio's
/// clock.
pub(crate) fn hub_calling_github(dir: &Path, api: String) -> Arc<Hub> {
    hub_timed(dir, vec![described()], Github::new(GithubConfig::at(api)), &CALLING_GITHUB)
}

pub(crate) fn hub_calling_github_given(dir: &Path, api: String, given: &[(&str, &str)]) -> Arc<Hub> {
    let github = Github::new(GithubConfig::at(api));
    Arc::new(hub_on(
        store_with_session(dir),
        HubDirs::in_dir(dir),
        local(dir),
        default_offers(),
        github,
        &CALLING_GITHUB,
        given,
    ))
}

pub(crate) fn hub_calling_github_again(dir: &Path, api: String) -> Arc<Hub> {
    let github = Github::new(GithubConfig::at(api));
    Arc::new(hub_on(open_in(dir), HubDirs::in_dir(dir), local(dir), default_offers(), github, &CALLING_GITHUB, &[]))
}

const CALLING_GITHUB: Timers = Timers { sign_in_pace: Timers::FOR_TESTS.sign_in_pace, ..Timers::DEFAULT };

/// Where a test's hub that isn't about GitHub has GitHub's API, which nothing serves, so a call that reaches it fails
/// at once.
pub(crate) const NO_GITHUB: &str = "http://127.0.0.1:9";

pub(super) fn hub_timed(dir: &Path, agents: Vec<AgentDescription>, github: Github, timers: &Timers) -> Arc<Hub> {
    let offers = agents.into_iter().map(offered_agent).collect();
    Arc::new(hub_on(store_with_session(dir), HubDirs::in_dir(dir), local(dir), offers, github, timers, &[]))
}

fn local(dir: &Path) -> Arc<dyn Provider> {
    let config = LocalConfig {
        worker_exe: dir.join("no-worker"),
        instances_dir: dir.join("instances"),
        workspaces_root: dir.join("workspaces"),
        clones_dir: dir.join("clones"),
        worker_logs_dir: dir.join("worker-logs"),
        environment: process::Environment::NONE,
        hub_address_file: None,
    };
    Arc::new(LocalProvider::new(config))
}

fn hub_on(
    store: Store,
    dirs: HubDirs,
    provider: Arc<dyn Provider>,
    agents: Vec<AgentOffer>,
    github: Github,
    timers: &Timers,
    given: &[(&str, &str)],
) -> Hub {
    let (store, providers) = (Arc::new(store), ProviderSet::only(provider));
    let path = dirs.data.join("bin").display().to_string();
    let vars: Vec<(&str, &str)> = [("PATH", path.as_str())].into_iter().chain(given.iter().copied()).collect();
    let machine = crate::machine_environment::MachineEnvironment::only(&vars);
    let endpoints = Arc::new(Endpoints::in_dir(&dirs.data, Arc::clone(&store)));
    Hub::new(Build::UNSTAMPED, store, dirs, &endpoints, providers, github, machine, agents, HubStart::ByHand, timers)
}

pub(crate) fn hub_provided_by(dir: &Path, provider: Arc<dyn Provider>, agents: Vec<AgentDescription>) -> Hub {
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    let offers = agents.into_iter().map(offered_agent).collect();
    hub_on(store_with_session(dir), HubDirs::in_dir(dir), provider, offers, github, &Timers::DEFAULT, &[])
}

/// On the store `dir` has, as a restart opens it.
pub(crate) fn hub_provided_again_by(dir: &Path, provider: Arc<dyn Provider>) -> Hub {
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    hub_on(open_in(dir), HubDirs::in_dir(dir), provider, default_offers(), github, &Timers::DEFAULT, &[])
}

pub(crate) fn hub_provided_in_memory(
    dir: &Path,
    provider: Arc<dyn Provider>,
    dial: &InMemoryDial,
    agents: Vec<AgentDescription>,
) -> Hub {
    dialing_in_memory(hub_provided_by(dir, provider, agents), dial)
}

/// As [`hub_provided_in_memory`], reading GitHub at `api` as often as a test's hub does. `again` opens the store `dir`
/// has, as a restart does, rather than making one.
pub(crate) fn hub_reading_in_memory(
    dir: &Path,
    provider: Arc<dyn Provider>,
    dial: &InMemoryDial,
    api: String,
    again: bool,
) -> Hub {
    let store = if again { open_in(dir) } else { store_with_session(dir) };
    let github = Github::new(GithubConfig::at(api));
    let hub = hub_on(store, HubDirs::in_dir(dir), provider, default_offers(), github, &Timers::FOR_TESTS, &[]);
    dialing_in_memory(hub, dial)
}

fn dialing_in_memory(mut hub: Hub, dial: &InMemoryDial) -> Hub {
    hub.incoming = Incoming::in_memory(Arc::clone(&hub.store), dial);
    hub
}

/// As `hub_in`, with `provider` as the provider `elsewhere`.
pub(crate) fn hub_with_provider(dir: &Path, provider: Arc<ProgramProvider>) -> Hub {
    let mut hub = hub_provided_by(dir, local(dir), vec![described()]);
    Arc::make_mut(hub.providers.get_mut()).add("elsewhere".into(), provider);
    hub
}

pub(crate) fn store_of(hub: &Hub) -> &Arc<Store> {
    &hub.store
}

pub(crate) fn tool_servers_of(hub: &Hub) -> &crate::tool_servers::ToolServers {
    &hub.tool_servers
}

pub(crate) fn terminal_in_w(id: &str) -> protocol::client::terminals::TerminalOpen {
    let size = protocol::terminal::TerminalSize { cols: 80, rows: 24 };
    protocol::client::terminals::TerminalOpen { workspace_id: "w".into(), id: id.into(), size }
}

pub(crate) fn writing(run: RunId, text: &str) -> Tail {
    let mut tail = Tail::default();
    let change = DeltaChange::Thinking { index: 0, text: text.into() };
    let delta = StreamDelta { run: Some(run), message_id: text.into(), subagent: None, change };
    tail.apply(&delta);
    tail
}

/// A hub with `w`'s worktree at `/w`, and no worker it can start for it.
pub(crate) fn hub_with_worktree(dir: &Path) -> Arc<Hub> {
    let hub = hub_in(dir);
    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    hub
}

/// Records `w` as archived, with nothing else archiving does.
pub(crate) fn archived(hub: &Hub) {
    use crate::store::{Ended, Move};
    hub.store.start_move(&"w".into(), Move::Archive).unwrap().unwrap();
    hub.store.end_move(&"w".into(), Move::Archive, Ended::Done).unwrap();
}

pub(crate) fn changes(added: u64, removed: u64) -> protocol::model::ChangeSummary {
    use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, LineCounts};
    let file = ChangedFile {
        path: "a.rs".into(),
        from: None,
        status: ChangeStatus::Modified,
        lines: Some(LineCounts { added, removed }),
        version: None,
        name_not_utf8: false,
    };
    ChangeSummary::new("base".into(), vec![file])
}
