use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use protocol::client::accounts::AccountConnect;
use protocol::client::agent_catalog::RefreshOutcome;
use protocol::model::{AgentKind, CliVersion, LoginToken, ModelListKey, ModelLookup, ModelService, ProviderName};
use providers::WorkerEnvironment;

use super::super::model_lists::ASK_AGAIN_AFTER;
use super::pinning::{
    catalog, discoverable_codex_with, hub_with_offers, hub_with_providers, memory_provider, per_workspace_env,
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
        Ok(catalog("m1", "Model 1"))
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
        Ok(catalog("m1", "Model 1"))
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
        Ok(catalog("fresh", "Fresh Model"))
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
        Ok(catalog("recovered", "Recovered"))
    })));
    hub.publish_providers().await;

    let key = preflight(ProviderName::LOCAL, Some("0.178.0"));
    let _ = hub.reconcile_model_catalogs().await;
    let mut watch = hub.model_lists.held.lock().get(&key).unwrap().list.subscribe();
    assert_eq!(watch.borrow().lookup, ModelLookup::Asking);

    // Advance past the 11-minute work limit under paused time, then resume real time so `after`'s 15s budget does not
    // auto-advance past SQLite's blocking thread before `settle_model_list` commits.
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_mins(11)).await;
    tokio::time::resume();
    let settled = tokio::time::timeout(
        Duration::from_secs(5),
        watch.wait_for(|list| matches!(list.lookup, ModelLookup::Failed { .. })),
    )
    .await
    .expect("timed-out lookup settled as Failed")
    .unwrap();
    assert!(matches!(settled.lookup, ModelLookup::Failed { .. }));
    drop(settled);

    assert_eq!(hub.refresh_model_catalog(key.clone()).await.unwrap(), RefreshOutcome::Started);
    let recovered =
        tokio::time::timeout(Duration::from_secs(5), watch.wait_for(|list| list.lookup == ModelLookup::Answered))
            .await
            .expect("retry lookup settled as Answered")
            .unwrap();
    assert_eq!(recovered.lookup, ModelLookup::Answered);
}
