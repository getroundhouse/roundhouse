use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hub::GhRead;
use parking_lot::Mutex;
use protocol::capability::settings::ModelCatalog;
use protocol::client::ApiError;
use protocol::client::updates::{Channel, Check, Reading, UpdateAttempt};
use protocol::model::{
    AccountId, AgentKind, GithubToken, ModelList, ModelListKey, ModelLookup, ProviderName, Rev, SshLogin,
};
use protocol::worker::WorkerRequest;
use test_worker::{RequestHook, WorkerAnswer};
use tokio::sync::oneshot;

use crate::harness::TestHub;
use crate::runtime;
use crate::stand_ins::{GhStandIn, pairing_link};

/// The `gh` program on the hub's machine, in memory. [`TestHub::github`] is the GitHub accounts the hub holds.
pub struct GhHandle<'a>(&'a TestHub);

/// Live mutator for the hub's in-memory `ssh` stand-in.
pub struct SshHandle<'a>(&'a TestHub);

/// Live mutator for the hub's in-memory pairing host stand-in.
pub struct PairingHandle<'a>(&'a TestHub);

impl GhHandle<'_> {
    fn set(&self, edit: impl FnOnce(&mut GhStandIn)) {
        self.0.stand_ins.gh.set(edit);
    }

    /// Configures `gh` as logged in to `username` with `token` for both the account chooser and local agents.
    pub fn logged_in(&self, username: &str, token: &str) {
        let read = GhRead::LoggedIn { username: username.into(), token: Some(GithubToken::new(token)), renews: false };
        self.set(|gh| {
            gh.taken_out = Ok(read.clone());
            gh.as_agents = Ok(read);
        });
    }

    pub fn set_as_agents(&self, result: Result<GhRead, String>) {
        self.set(|gh| gh.as_agents = result);
    }
}

impl SshHandle<'_> {
    pub fn set(&self, login: SshLogin) {
        self.0.stand_ins.ssh.set(|said| *said = login);
    }
}

impl PairingHandle<'_> {
    /// Enables pairing with the default test hub name, code, and relay.
    pub fn allow(&self) {
        self.0.stand_ins.pairing.set(|pairing| *pairing = Ok(pairing_link()));
    }
}

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    pub fn gh(&self) -> GhHandle<'_> {
        GhHandle(self)
    }

    pub fn ssh(&self) -> SshHandle<'_> {
        SshHandle(self)
    }

    pub fn pairing(&self) -> PairingHandle<'_> {
        PairingHandle(self)
    }

    /// Offers `catalog` for `agent` on the local provider (checkout-free).
    pub fn offer_models(&self, agent: AgentKind, catalog: &ModelCatalog) {
        self.offer_models_on(agent, ProviderName::from(ProviderName::LOCAL), catalog);
    }

    /// Offers `catalog` for `agent` on `provider`.
    pub fn offer_models_on(&self, agent: AgentKind, provider: ProviderName, catalog: &ModelCatalog) {
        let key = ModelListKey::Preflight { agent, provider, account: None, cli_version: None };
        let list = ModelList { key, lookup: ModelLookup::Answered, rev: Rev::default() };
        self.add_model_list(list, Some(catalog.clone()));
    }

    pub fn add_model_list(&self, list: ModelList, catalog: Option<ModelCatalog>) {
        runtime::block_on(self.hub.seed_model_list(list, catalog)).unwrap();
    }

    pub fn set_hub_update(&self, check: Check, attempt: Option<UpdateAttempt>) {
        self.hub.seed_hub_update(check, attempt);
    }

    /// Seed the status a client sees, including an older hub that omits its channel.
    pub fn set_hub_channel(&self, channel: Option<Channel>, ahead: bool) {
        self.hub.seed_hub_channel(channel, ahead);
    }

    pub fn offer_hub_update(&self, version: &str) {
        let reading = Reading { at_ms: crate::NOW_MS, version: Some(version.to_owned()) };
        self.set_hub_update(Check::Checked(reading), None);
    }

    pub fn advance_clock(&self, by_ms: i64) -> i64 {
        self.clock.advance(by_ms)
    }

    /// Installs an in-memory preflight stand-in and starts the hub's proactive catalog watcher if not already running.
    pub fn on_model_preflight(
        &self,
        hook: impl Fn(AgentKind, &ProviderName, Option<&AccountId>) -> Result<ModelCatalog, ApiError>
        + Send
        + Sync
        + 'static,
    ) {
        self.on_preflight_answer(move |agent, provider, account| {
            hook(agent, provider, account).map(|catalog| hub::PreflightAnswer::Found { catalog, account: None })
        });
    }

    /// Installs an in-memory preflight stand-in returning the full [`hub::PreflightAnswer`] (including signed-out).
    pub fn on_preflight_answer(
        &self,
        hook: impl Fn(AgentKind, &ProviderName, Option<&AccountId>) -> Result<hub::PreflightAnswer, ApiError>
        + Send
        + Sync
        + 'static,
    ) {
        self.hub.set_preflight_stand_in(Some(Arc::new(hook)));
        let mut watcher = self.catalog_watcher.lock();
        if watcher.is_none() {
            let _entered = runtime::handle().enter();
            *watcher = Some(self.hub.start_catalog_watcher());
        } else {
            self.hub.wake_catalogs();
        }
    }

    /// Keeps an auxiliary test resource (such as a local stand-in server) alive until this hub drops.
    pub fn keep_alive(&self, value: impl Send + Sync + 'static) {
        self.kept.lock().push(Box::new(value));
    }

    pub fn reconcile_models(&self) {
        runtime::block_on(self.hub.reconcile_catalogs());
    }

    pub fn on_worker_request(&self, hook: impl Fn(&WorkerRequest) -> Option<WorkerAnswer> + Send + Sync + 'static) {
        let hook: RequestHook = Arc::new(hook);
        self.registry.set_on_request(Some(hook));
    }

    /// Holds matching worker requests on every existing and future worker until [`HeldWorker::release`] (or drop).
    pub fn hold_worker(&self, matches: impl Fn(&WorkerRequest) -> bool + Send + Sync + 'static) -> HeldWorker {
        let gate = Arc::new(HeldWorkerState {
            holding: AtomicBool::new(true),
            runs: AtomicUsize::new(0),
            waiters: Mutex::new(Vec::new()),
        });
        let gate_hook = Arc::clone(&gate);
        self.on_worker_request(move |req| {
            if !matches(req) || !gate_hook.holding.load(Ordering::SeqCst) {
                return None;
            }
            gate_hook.runs.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = oneshot::channel();
            gate_hook.waiters.lock().push(tx);
            Some(WorkerAnswer::Hold(rx))
        });
        HeldWorker { gate, registry: self.registry.clone() }
    }
}

struct HeldWorkerState {
    holding: AtomicBool,
    runs: AtomicUsize,
    waiters: Mutex<Vec<oneshot::Sender<()>>>,
}

/// Gate holding matching worker requests until [`HeldWorker::release`] or drop.
pub struct HeldWorker {
    gate: Arc<HeldWorkerState>,
    registry: test_worker::WorkerRegistry,
}

impl HeldWorker {
    pub fn runs(&self) -> usize {
        self.gate.runs.load(Ordering::SeqCst)
    }

    pub fn release(&self) {
        self.gate.holding.store(false, Ordering::SeqCst);
        for waiter in self.gate.waiters.lock().drain(..) {
            let _ = waiter.send(());
        }
    }

    pub fn hold_again(&self) {
        self.gate.holding.store(true, Ordering::SeqCst);
    }
}

impl Drop for HeldWorker {
    fn drop(&mut self) {
        self.release();
        self.registry.set_on_request(None);
    }
}
