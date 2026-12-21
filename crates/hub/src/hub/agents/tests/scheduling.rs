use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use protocol::client::accounts::AccountConnect;
use protocol::client::agent_catalog::RefreshOutcome;
use protocol::model::{AgentKind, CliVersion, LoginToken, ModelListKey, ModelLookup, ModelService, ProviderName};
use providers::WorkerEnvironment;

use super::super::model_lists::{ASK_AGAIN_AFTER, LookupState};
use super::pinning::{
    catalog, discoverable_codex_with, found, hub_with_offers, hub_with_providers, memory_provider, per_workspace_env,
    preflight, wait_answered,
};
use crate::logins::plan_session;

struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
}

struct Release(Arc<Gate>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl Gate {
    fn closed() -> (Arc<Self>, Release) {
        let gate = Arc::new(Self { open: Mutex::new(false), changed: Condvar::new() });
        (Arc::clone(&gate), Release(gate))
    }

    fn wait(&self) {
        let mut open = self.open.lock();
        while !*open {
            self.changed.wait(&mut open);
        }
    }

    fn release(&self) {
        *self.open.lock() = true;
        self.changed.notify_all();
    }
}

#[tokio::test]
async fn refresh_rejects_chatgpt_plan_as_preflight_and_non_plan_as_direct() {
    let dir = tempfile::tempdir().unwrap();
    let offer = discoverable_codex_with(Some("0.178.0"), Some(ModelService::OpenAi));
    let hub = hub_with_offers(dir.path(), false, vec![offer], vec![memory_provider("sandbox", per_workspace_env())]);
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    hub.set_preflight_stand_in(Some(Arc::new(move |_, _, _| {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(found("m1", "Model 1"))
    })));
    hub.publish_providers().await;

    let mut plan = plan_session("ws-1", "access-tok");
    plan.expires_at_ms += hub.now_ms();
    let plan_account = hub.logins.connect_plan(AgentKind::Codex, None, plan, hub.now_ms()).unwrap().account;
    let manual = hub
        .account_connect(AccountConnect {
            agent: AgentKind::Codex,
            token: LoginToken::new("manual-tok"),
            name: "Manual".into(),
            account: None,
        })
        .await
        .unwrap();

    let wrong_preflight = ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "sandbox".into(),
        account: Some(plan_account.id),
        cli_version: Some(CliVersion::new("0.178.0")),
    };
    let RefreshOutcome::Unavailable { reason } = hub.refresh_model_catalog(wrong_preflight).await.unwrap() else {
        panic!("expected ChatGPT plan preflight refresh to be refused");
    };
    assert!(reason.contains("direct"), "{reason}");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no preflight worker started for direct plan");

    let wrong_direct =
        ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: manual.id };
    assert!(matches!(hub.refresh_model_catalog(wrong_direct).await.unwrap(), RefreshOutcome::Unavailable { .. }));
}

#[tokio::test(start_paused = true)]
async fn retired_periodic_key_does_not_schedule_repeated_wakes() {
    let dir = tempfile::tempdir().unwrap();
    let offer = discoverable_codex_with(Some("0.178.0"), Some(ModelService::OpenAi));
    let hub = hub_with_offers(dir.path(), false, vec![offer], Vec::new());
    hub.publish_providers().await;

    let local_ambient = preflight(ProviderName::LOCAL, Some("0.178.0"));
    hub.model_list_answered(&local_ambient, catalog("m1", "Model 1")).await;

    // Switching default to a ChatGPT plan retires local ambient from desired keys while keeping it held.
    let mut plan = plan_session("ws-1", "access-tok");
    plan.expires_at_ms += hub.now_ms();
    let plan_account = hub.logins.connect_plan(AgentKind::Codex, None, plan, hub.now_ms()).unwrap().account;
    let direct_key =
        ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: plan_account.id };

    tokio::time::advance(ASK_AGAIN_AFTER + Duration::from_secs(10)).await;
    let (desired, deferred) = hub.reconcile_model_catalogs().await;
    assert!(!desired.contains(&local_ambient));
    assert!(desired.contains(&direct_key));
    assert!(!deferred);
    assert!(hub.model_list_held(&local_ambient).is_some(), "retired list still held");
    // Only desired keys contribute to next_due_at; the overdue retired ambient list does not trigger 1s spins.
    assert!(hub.model_lists.next_due_at(&hub.observations, &desired).is_none());
}

#[tokio::test]
async fn five_gated_cold_lookups_defer_fifth_and_warm_it_when_a_slot_frees() {
    let dir = tempfile::tempdir().unwrap();
    let extra = vec![
        memory_provider("p1", WorkerEnvironment::HUB_MACHINE),
        memory_provider("p2", WorkerEnvironment::HUB_MACHINE),
        memory_provider("p3", WorkerEnvironment::HUB_MACHINE),
        memory_provider("p4", WorkerEnvironment::HUB_MACHINE),
    ];
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), extra);
    let (gate, _release) = Gate::closed();
    let started = Arc::new(AtomicUsize::new(0));
    let (wait_gate, count) = (Arc::clone(&gate), Arc::clone(&started));
    hub.set_preflight_stand_in(Some(Arc::new(move |_, _, _| {
        count.fetch_add(1, Ordering::SeqCst);
        wait_gate.wait();
        Ok(found("m1", "Model 1"))
    })));
    hub.publish_providers().await;

    let watcher = tokio::spawn(Arc::clone(&hub).watch_model_catalogs());
    waiting::task::until(Duration::from_secs(5), "first four cold lookups running", || {
        started.load(Ordering::SeqCst) == 4
    })
    .await;

    let keys: Vec<_> =
        [ProviderName::LOCAL, "p1", "p2", "p3", "p4"].into_iter().map(|p| preflight(p, Some("0.178.0"))).collect();
    for key in &keys {
        assert!(
            !matches!(hub.model_list_held(key).map(|list| list.lookup), Some(ModelLookup::Failed { .. })),
            "capacity-limited lookup must defer rather than fail: {key}"
        );
    }

    gate.release();
    for key in &keys {
        wait_answered(&hub, key).await;
    }
    watcher.abort();
}

#[tokio::test]
async fn model_catalog_serves_saved_answer_immediately_while_proactive_refresh_is_asking() {
    let dir = tempfile::tempdir().unwrap();
    let key = preflight(ProviderName::LOCAL, Some("0.178.0"));
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), Vec::new());
    hub.publish_providers().await;
    hub.model_list_answered(&key, catalog("saved", "Saved Model")).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_with_providers(dir.path(), true, Some("0.178.0"), Vec::new());
    let (gate, _release) = Gate::closed();
    let wait_gate = Arc::clone(&gate);
    again.set_preflight_stand_in(Some(Arc::new(move |_, _, _| {
        wait_gate.wait();
        Ok(found("fresh", "Fresh Model"))
    })));
    again.publish_providers().await;
    let _ = again.reconcile_model_catalogs().await;
    assert_eq!(again.model_list_held(&key).unwrap().lookup, ModelLookup::Asking);

    // Must return the saved catalog immediately without blocking on the gated proactive refresh.
    let resolved = tokio::time::timeout(
        Duration::from_secs(2),
        again.model_catalog(key.clone(), again.holding_observations().await),
    )
    .await
    .expect("model_catalog must not block when a saved catalog exists")
    .unwrap();
    assert_eq!(resolved, catalog("saved", "Saved Model"));

    gate.release();
    wait_answered(&again, &key).await;
}

#[tokio::test(start_paused = true)]
async fn timed_out_lookup_settles_failed_and_allows_retry() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), Vec::new());
    let (gate, _release) = Gate::closed();
    let calls = Arc::new(AtomicUsize::new(0));
    let (wait_gate, count) = (Arc::clone(&gate), Arc::clone(&calls));
    hub.set_preflight_stand_in(Some(Arc::new(move |_, _, _| {
        if count.fetch_add(1, Ordering::SeqCst) == 0 {
            wait_gate.wait();
        }
        Ok(found("recovered", "Recovered"))
    })));
    hub.publish_providers().await;

    let key = preflight(ProviderName::LOCAL, Some("0.178.0"));
    let _ = hub.reconcile_model_catalogs().await;
    let mut watch = hub.model_lists.held.lock().get(&key).unwrap().entry.subscribe();
    assert_eq!(watch.borrow().state, LookupState::Asking);

    // Advance past the 11-minute work limit under paused time, then resume real time so `after`'s 15s budget does not
    // auto-advance past SQLite's blocking thread before `settle_model_list` commits.
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_mins(11)).await;
    tokio::time::resume();
    let settled = tokio::time::timeout(
        Duration::from_secs(5),
        watch.wait_for(|entry| matches!(entry.state, LookupState::Failed(_))),
    )
    .await
    .expect("timed-out lookup settled as Failed")
    .unwrap();
    assert!(matches!(settled.state, LookupState::Failed(_)));
    drop(settled);

    assert_eq!(hub.refresh_model_catalog(key.clone()).await.unwrap(), RefreshOutcome::Started);
    let recovered =
        tokio::time::timeout(Duration::from_secs(5), watch.wait_for(|entry| entry.state == LookupState::Answered))
            .await
            .expect("retry lookup settled as Answered")
            .unwrap();
    assert_eq!(recovered.state, LookupState::Answered);
}

struct BlockingCreateProvider {
    events: Arc<Mutex<Vec<&'static str>>>,
    entered: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

#[async_trait::async_trait]
impl providers::Provider for BlockingCreateProvider {
    fn name(&self) -> &'static str {
        "blocking"
    }

    fn capabilities(&self) -> providers::Capabilities {
        providers::Capabilities::default()
    }

    async fn environment(&self) -> Result<WorkerEnvironment, providers::ProviderError> {
        Ok(per_workspace_env())
    }

    fn starts_or_stops_within(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn workers_reach(&self) -> providers::WorkerReach {
        providers::WorkerReach::Loopback
    }

    async fn create(
        &self,
        _instance_id: &protocol::model::InstanceId,
        _from: Option<&protocol::model::InstanceId>,
        _size: Option<providers::Size>,
    ) -> Result<(), providers::ProviderError> {
        self.entered.notify_one();
        self.release.notified().await;
        self.events.lock().push("create");
        Ok(())
    }

    async fn start(
        &self,
        _instance_id: &protocol::model::InstanceId,
        _workers: &providers::WorkerBuilds,
        _ticket: Option<&protocol::dialing::WorkerTicket>,
    ) -> Result<(), providers::ProviderError> {
        self.events.lock().push("start");
        Ok(())
    }

    async fn end_worker(&self, _instance_id: &protocol::model::InstanceId) -> Result<(), providers::ProviderError> {
        Ok(())
    }

    async fn kill_worker(&self, _instance_id: &protocol::model::InstanceId) -> Result<(), providers::ProviderError> {
        Ok(())
    }

    async fn destroy(&self, _instance_id: &protocol::model::InstanceId) -> Result<(), providers::ProviderError> {
        self.events.lock().push("destroy");
        Ok(())
    }

    async fn list(&self) -> Result<Vec<providers::Instance>, providers::ProviderError> {
        Ok(Vec::new())
    }

    async fn make_base_image(
        &self,
        _instance_id: &protocol::model::InstanceId,
    ) -> Result<Option<u64>, providers::ProviderError> {
        Ok(None)
    }
}

#[tokio::test]
async fn shutdown_waits_for_in_flight_create_before_destroy_and_blocks_later_preflights() {
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let provider: Arc<dyn providers::Provider> = Arc::new(BlockingCreateProvider {
        events: Arc::clone(&events),
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    });
    let hub = hub_with_offers(dir.path(), false, vec![discoverable_codex_with(Some("0.178.0"), None)], vec![provider]);
    hub.publish_providers().await;

    let request = protocol::worker::preflight::ModelDiscoveryRequest {
        agent: AgentKind::Codex,
        cli_source: protocol::model::CliSource::Managed,
        login: None,
        timeout_ms: 5_000,
    };
    let slot = super::super::ephemeral::EphemeralSlot::default();
    let hub_task = Arc::clone(&hub);
    let slot_task = Arc::clone(&slot);
    let req_task = request.clone();
    let lookup = tokio::spawn(async move {
        hub_task.preflight_models_v7(&ProviderName::from("blocking"), req_task, None, &slot_task).await
    });

    entered.notified().await;
    lookup.abort();
    let _ = lookup.await;

    let stopping = tokio::spawn({
        let hub = Arc::clone(&hub);
        async move { hub.stop_preflight_workers().await }
    });
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
    assert!(events.lock().is_empty(), "destroy must wait for the in-flight create call to return");

    release.notify_one();
    tokio::time::timeout(Duration::from_secs(5), stopping).await.expect("shutdown finished").unwrap();
    assert_eq!(*events.lock(), vec!["create", "destroy"]);

    let late_slot = super::super::ephemeral::EphemeralSlot::default();
    let err = hub
        .preflight_models_v7(&ProviderName::from("blocking"), request, None, &late_slot)
        .await
        .expect_err("preflight after stop_preflight_workers must be rejected");
    assert_eq!(err.code, protocol::client::ErrorCode::Unavailable);
    assert_eq!(*events.lock(), vec!["create", "destroy"]);
}
