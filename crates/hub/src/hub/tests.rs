use std::path::Path;
use std::sync::Arc;

use github::{Github, GithubConfig, PullRequests, References, Script, StandIn};
use protocol::Build;
use protocol::capability::Capabilities;
use protocol::capability::settings::Effort;
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::{ApiError, ErrorCode, HubStart};
use protocol::model::{
    AgentDescription, AgentKind, Apart, Branch, BranchName, Branches, CommitId, Head, LoginDescription, RemoteName,
    RepoUrl, RunId, SessionId, Upstream,
};
use protocol::tail::{DeltaChange, StreamDelta, Tail};
use providers::Provider;
use providers::local::{LocalConfig, LocalProvider};
use tokio::sync::oneshot;

use super::{Hub, HubDirs};
use crate::github_logins::Connect;
use crate::incoming::Endpoints;
use crate::provider_link::ProgramProvider;
use crate::provider_set::ProviderSet;
use crate::session::{CarriedOver, Item, LiveSession, Starting};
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

pub(crate) fn claimed() -> Capabilities {
    use protocol::capability::{Claimed, approvals, context, settings};
    let modes = protocol::fixtures::modes();
    let compaction = context::Compaction { keeping: context::Keeping::Read };
    let sonnet = protocol::fixtures::offer("sonnet", "Sonnet", &[Effort::Low, Effort::High], Effort::High);
    let offered = settings::Models::Static(settings::ModelCatalog { offered: vec![sonnet], default_model: None });
    Capabilities {
        approvals: approvals::Claims { modes: Some(modes), ..approvals::Claims::default() },
        settings: settings::Claims { models: Some(offered), effort: Some(Claimed {}), ..settings::Claims::default() },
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

/// A hub on a machine Chrome for Testing has no build for, which runs no browser.
pub(crate) fn hub_running_no_browser(dir: &Path) -> Arc<Hub> {
    let (github, dirs) =
        (Github::new(GithubConfig::at(NO_GITHUB.to_string())), HubDirs { browser: None, ..HubDirs::in_dir(dir) });
    Arc::new(hub_on(store_with_session(dir), dirs, local(dir), vec![described()], github, &Timers::DEFAULT, &[]))
}

pub(crate) fn hub_describing(dir: &Path, agents: Vec<AgentDescription>) -> Arc<Hub> {
    hub_of(dir, agents, Github::new(GithubConfig::at(NO_GITHUB.to_string())))
}

pub(crate) fn hub_in_again(dir: &Path) -> Arc<Hub> {
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    Arc::new(hub_on(open_in(dir), HubDirs::in_dir(dir), local(dir), vec![described()], github, &Timers::DEFAULT, &[]))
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
        vec![described()],
        github,
        &CALLING_GITHUB,
        given,
    ))
}

pub(crate) fn hub_calling_github_again(dir: &Path, api: String) -> Arc<Hub> {
    let github = Github::new(GithubConfig::at(api));
    Arc::new(hub_on(open_in(dir), HubDirs::in_dir(dir), local(dir), vec![described()], github, &CALLING_GITHUB, &[]))
}

const CALLING_GITHUB: Timers = Timers { sign_in_pace: Timers::FOR_TESTS.sign_in_pace, ..Timers::DEFAULT };

/// Looks at a worker of another build as often as a test's hub does, so a test sees it replaced within a few looks.
pub(crate) fn hub_looking_often(dir: &Path) -> Arc<Hub> {
    let timers = Timers { look_every: Timers::FOR_TESTS.look_every, ..Timers::DEFAULT };
    hub_timed(dir, vec![described()], Github::new(GithubConfig::at(NO_GITHUB.to_string())), &timers)
}

/// Where a test's hub that isn't about GitHub has GitHub's API, which nothing serves, so a call that reaches it fails
/// at once.
pub(crate) const NO_GITHUB: &str = "http://127.0.0.1:9";

fn hub_of(dir: &Path, agents: Vec<AgentDescription>, github: Github) -> Arc<Hub> {
    hub_timed(dir, agents, github, &Timers::DEFAULT)
}

fn hub_timed(dir: &Path, agents: Vec<AgentDescription>, github: Github, timers: &Timers) -> Arc<Hub> {
    Arc::new(hub_on(store_with_session(dir), HubDirs::in_dir(dir), local(dir), agents, github, timers, &[]))
}

fn local(dir: &Path) -> Arc<dyn Provider> {
    let config = LocalConfig {
        worker_exe: dir.join("no-worker"),
        instances_dir: dir.join("instances"),
        workspaces_root: dir.join("workspaces"),
        clones_dir: dir.join("clones"),
        worker_logs_dir: dir.join("worker-logs"),
        environment: process::Environment::NONE,
        dials: false,
        hub_address_file: None,
    };
    Arc::new(LocalProvider::new(config))
}

fn hub_on(
    store: Store,
    dirs: HubDirs,
    provider: Arc<dyn Provider>,
    agents: Vec<AgentDescription>,
    github: Github,
    timers: &Timers,
    given: &[(&str, &str)],
) -> Hub {
    let (store, providers) = (Arc::new(store), ProviderSet::only(provider));
    // Only `bin` in the test's directory, where a test about `gh` puts a stand-in for it, so no test runs the real one.
    let path = dirs.data.join("bin").display().to_string();
    let vars: Vec<(&str, &str)> = [("PATH", path.as_str())].into_iter().chain(given.iter().copied()).collect();
    let machine = crate::machine_environment::MachineEnvironment::only(&vars);
    let endpoints = Arc::new(Endpoints::in_dir(&dirs.data, Arc::clone(&store)));
    Hub::new(Build::UNSTAMPED, store, dirs, &endpoints, providers, github, machine, agents, HubStart::ByHand, timers)
}

pub(super) fn hub_provided_by(dir: &Path, provider: Arc<dyn Provider>, agents: Vec<AgentDescription>) -> Hub {
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    hub_on(store_with_session(dir), HubDirs::in_dir(dir), provider, agents, github, &Timers::DEFAULT, &[])
}

pub(super) fn hub_provided_in_memory(
    dir: &Path,
    provider: Arc<dyn Provider>,
    dial: crate::incoming::InMemoryDial,
    agents: Vec<AgentDescription>,
) -> Hub {
    dialing_in_memory(hub_provided_by(dir, provider, agents), dial)
}

/// As [`hub_provided_in_memory`], reading GitHub at `api` as often as a test's hub does. `again` opens the store `dir`
/// has, as a restart does, rather than making one.
pub(super) fn hub_reading_in_memory(
    dir: &Path,
    provider: Arc<dyn Provider>,
    dial: crate::incoming::InMemoryDial,
    api: String,
    again: bool,
) -> Hub {
    let store = if again { open_in(dir) } else { store_with_session(dir) };
    let github = Github::new(GithubConfig::at(api));
    dialing_in_memory(
        hub_on(store, HubDirs::in_dir(dir), provider, vec![described()], github, &Timers::FOR_TESTS, &[]),
        dial,
    )
}

fn dialing_in_memory(mut hub: Hub, dial: crate::incoming::InMemoryDial) -> Hub {
    hub.incoming = crate::incoming::Incoming::in_memory(Arc::clone(&hub.store), dial);
    hub
}

/// As `hub_in`, with `provider` as the provider `elsewhere`.
pub(crate) fn hub_with_provider(dir: &Path, provider: Arc<ProgramProvider>) -> Hub {
    let mut hub = hub_provided_by(dir, local(dir), vec![described()]);
    Arc::make_mut(hub.providers.get_mut()).add("elsewhere".into(), provider);
    hub
}

/// A stand-in for `w`'s worker, which fails every call, as `hub`'s worker.
pub(crate) fn stand_in_worker(hub: &Hub) -> Arc<WorkerLink> {
    let link = WorkerLink::answering(|_| Some(Err(ApiError::new(ErrorCode::Worker, "a stand-in does nothing"))));
    serving(hub, &link);
    link
}

pub(crate) fn store_of(hub: &Hub) -> &Arc<Store> {
    &hub.store
}

pub(crate) fn tool_servers_of(hub: &Hub) -> &crate::tool_servers::ToolServers {
    &hub.tool_servers
}

pub(crate) fn serving(hub: &Hub, link: &Arc<WorkerLink>) {
    hub.workers.lock().insert("w".into(), link.clone());
}

/// What a stand-in worker answers a request its test isn't about: its tools served, on the port asked for or else on
/// 4100, as every launch asks first, and anything else done.
pub(crate) fn taken(request: &protocol::worker::WorkerRequest) -> protocol::worker::WorkerResponse {
    use protocol::worker::{ServeTools, ToolsServing, WorkerRequest, WorkerResponse};
    if let WorkerRequest::ServeTools(ServeTools { port }) = request {
        return WorkerResponse::ToolsServing(ToolsServing { port: port.unwrap_or(4100) });
    }
    WorkerResponse::Ok
}

pub(crate) fn taking_worker(hub: &Hub) -> (Arc<WorkerLink>, Arc<parking_lot::Mutex<Vec<String>>>) {
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let kept = asked.clone();
    let link = WorkerLink::answering(move |request| {
        kept.lock().push(serde_json::to_string(&request).unwrap());
        Some(Ok(protocol::worker::WorkerResponse::Ok))
    });
    hub.workers.lock().insert("w".into(), link.clone());
    (link, asked)
}

pub(crate) fn terminal_in_w(id: &str) -> protocol::client::terminals::TerminalOpen {
    let size = protocol::terminal::TerminalSize { cols: 80, rows: 24 };
    protocol::client::terminals::TerminalOpen { workspace_id: "w".into(), id: id.into(), size }
}

pub(crate) fn carried_on(hub: &Arc<Hub>, link: &WorkerLink, run: RunId) -> Arc<LiveSession> {
    let id: SessionId = "s".into();
    let starting = Starting::read(&hub.store, &id).unwrap();
    let carried = CarriedOver { link: link.id, run, recorded: None, untaken: Vec::new() };
    hub.sessions.lock().keep(&id, || LiveSession::start(hub, starting, Some(carried))).unwrap()
}

pub(crate) fn started_again(hub: &Arc<Hub>, link: &WorkerLink, run: RunId) -> Arc<LiveSession> {
    hub.sessions.lock().live.remove(&SessionId::from("s"));
    carried_on(hub, link, run)
}

pub(crate) async fn flushed(live: &LiveSession) {
    let (done, taken) = oneshot::channel();
    live.send_item(Item::Flush(done)).await;
    taken.await.unwrap();
}

pub(crate) fn writing(run: RunId, text: &str) -> Tail {
    let mut tail = Tail::default();
    let change = DeltaChange::Thinking { index: 0, text: text.into() };
    let delta = StreamDelta { run: Some(run), message_id: text.into(), subagent: None, change };
    tail.apply(&delta);
    tail
}

/// A hub with `w`'s worktree at `/w`, so what needs it can go through a stand-in for its worker.
pub(crate) fn hub_with_worktree(dir: &Path) -> Arc<Hub> {
    let hub = hub_in(dir);
    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    hub
}

/// Its repository `r` is example/project on github.com, and its default GitHub account is `ada`, whose token is
/// `a-token`. It runs with a test's timers, since a test that calls a stand-in can't pause tokio's clock.
pub(crate) fn hub_reading_github(dir: &Path, api: String) -> Arc<Hub> {
    hub_reading_github_timed(dir, api, &Timers::FOR_TESTS)
}

pub(crate) fn hub_reading_github_timed(dir: &Path, api: String, timers: &Timers) -> Arc<Hub> {
    let hub = hub_without_account(dir, api, timers);
    reading_as_ada(&hub);
    hub
}

pub(crate) fn hub_without_account(dir: &Path, api: String, timers: &Timers) -> Arc<Hub> {
    let hub = hub_timed(dir, vec![described()], Github::new(GithubConfig::at(api)), timers);
    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let address = protocol::model::RepoUrl::try_from("https://github.com/example/project".to_string()).unwrap();
    crate::hub::read_and_linked(&hub, &address);
    hub
}

/// Connects ada's account as connecting it would, without asking GitHub whose it is.
pub(crate) fn reading_as_ada(hub: &Hub) {
    connect_github(hub, 7, "ada", "a-token");
}

pub(crate) fn connect_github(hub: &Hub, id: u64, name: &str, token: &str) -> protocol::model::GithubAccountId {
    let asked = GithubAccountConnect { token: protocol::model::GithubToken::new(token), id: None };
    let connect = Connect::new(asked, crate::store::now_ms()).unwrap();
    let user = protocol::model::GithubUser { id: protocol::model::GithubUserId::new(id), name: name.into() };
    let owner = github::TokenOwner { user, profile: github::GithubProfile::default(), ends_at_ms: None };
    hub.github_logins.connected(&connect, &owner).unwrap().account.id
}

/// A stand-in for GitHub answering from the pull requests a test sets, and a hub reading it as [`hub_reading_github`]
/// makes one, with `w` on `branch` at `head-7`, pushed to origin's `branch` at the same commit, as the stand-in's
/// pull requests are from, and #7 is at.
pub(crate) async fn hub_on_github(dir: &Path) -> (Arc<Hub>, PullRequests, StandIn) {
    hub_on_github_timed(dir, &Timers::FOR_TESTS).await
}

pub(crate) async fn hub_on_github_timed(dir: &Path, timers: &Timers) -> (Arc<Hub>, PullRequests, StandIn) {
    hub_on_github_answering(dir, timers, None).await
}

pub(crate) async fn hub_on_github_with(dir: &Path, references: &References) -> (Arc<Hub>, PullRequests, StandIn) {
    hub_on_github_answering(dir, &Timers::FOR_TESTS, Some(references.clone())).await
}

async fn hub_on_github_answering(
    dir: &Path,
    timers: &Timers,
    references: Option<References>,
) -> (Arc<Hub>, PullRequests, StandIn) {
    let pull_requests = PullRequests::default();
    let github =
        StandIn::with(Script { pull_requests: Some(pull_requests.clone()), references, ..Script::default() }).await;
    let hub = hub_reading_github_timed(dir, github.api(), timers);
    hub.branches_known(&"w".into(), pushed("head-7", "head-7", (0, 0))).await;
    (hub, pull_requests, github)
}

/// `branch` checked out at `tip`, pushed to origin's `branch`, at `pushed`, `apart` from it as (ahead, behind), on
/// github.com.
pub(crate) fn pushed(tip: &str, pushed: &str, apart: (u32, u32)) -> Branches {
    let name = BranchName::from("branch");
    let upstream = Upstream {
        remote: RemoteName::from("origin"),
        name: name.clone(),
        tip: Some(CommitId::from(pushed)),
        address: Some(RepoUrl::try_from("https://github.com/example/project.git".to_string()).unwrap()),
        apart: Some(Apart { ahead: apart.0, behind: apart.1 }),
    };
    let branch = Branch { name: name.clone(), tip: CommitId::from(tip), upstream: Some(upstream) };
    Branches { head: Head::Branch { name }, had: vec![branch] }
}

/// Records `w` as archived, with nothing else archiving does.
pub(crate) fn archived(hub: &Hub) {
    use crate::store::{Ended, Move};
    hub.store.start_move(&"w".into(), Move::Archive).unwrap().unwrap();
    hub.store.end_move(&"w".into(), Move::Archive, Ended::Done).unwrap();
}

pub(crate) fn forget_github(hub: &Hub) {
    hub.github_cache.age(std::time::Duration::from_hours(24 * 8));
    hub.github_cache.keep(Vec::new(), crate::store::now_ms());
}

pub(crate) fn forget_github_but_a_summary(hub: &Hub) {
    let workspace = hub.store.get_workspace(&"w".into()).unwrap();
    let own = hub.known_of(&workspace).and_then(|found| found.pull_request).expect("w's pull request, read");
    forget_github(hub);
    let summary = protocol::model::PullRequest { history: None, stack: None, checks: None, ..own.pull_request };
    let number = protocol::model::IssueNumber::try_from(summary.number.get()).unwrap();
    let item = crate::github_cache::Item::new(&summary.repository, number);
    let kept = protocol::model::Reference::PullRequest(summary);
    hub.github_cache.keep(vec![(item, Ok(Some(kept)))], crate::store::now_ms());
}

pub(crate) fn github_kept(hub: &Hub, ask: &protocol::model::ReferenceAsk, reference: protocol::model::Reference) {
    let item = crate::github_cache::Item::new(&ask.repository, ask.number);
    hub.github_cache.keep(vec![(item, Ok(Some(reference)))], crate::store::now_ms());
}

pub(crate) fn changes(added: u64, removed: u64) -> protocol::model::ChangeSummary {
    use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, LineCounts};

    let lines = Some(LineCounts { added, removed });
    let file = ChangedFile {
        path: "a.rs".into(),
        from: None,
        status: ChangeStatus::Modified,
        lines,
        version: None,
        name_not_utf8: false,
    };
    ChangeSummary::new("base".into(), vec![file])
}
