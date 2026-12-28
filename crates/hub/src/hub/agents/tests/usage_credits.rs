use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::agent_catalog::{AgentCatalogClient, Catalog};
use protocol::client::switches::Switch;
use protocol::fixtures::offer;
use protocol::model::{AgentAccount, AgentKind, ModelName, ProviderName, Session, SessionId};
use rrpc::{Apply as _, Update};

use super::super::discovery::PreflightAnswer;
use super::pinning::{hub_with_providers, preflight, wait_answered};
use crate::hub::tests::store_of;
use crate::hub::{Hub, ModelContext};
use crate::store::tests::idle_session;

const EVERY: [&str; 2] = ["fable", "opus"];

/// What the CLI lists on every plan, led by the model Pro leaves out.
fn led_by_fable() -> ModelCatalog {
    let mut offered: Vec<_> =
        EVERY.map(|model| offer(model, model, &[Effort::High], Effort::High)).into_iter().collect();
    offered[0].credit_plans = vec!["Pro".into()];
    ModelCatalog { offered, default_model: Some(ModelName::named("fable")) }
}

fn names(catalog: &ModelCatalog) -> Vec<&str> {
    catalog.offered.iter().map(|offer| offer.model.as_str()).collect()
}

fn listed(catalog: &Catalog) -> Vec<&str> {
    catalog.entries[0].choices.catalog().map_or_else(Vec::new, names)
}

async fn for_a_start(hub: &Arc<Hub>) -> ModelCatalog {
    let context = ModelContext::Project { project: "r".into(), provider: None };
    hub.agent_for(AgentKind::Codex, context).await.unwrap().1
}

fn login(plan: &str) -> AgentAccount {
    AgentAccount { logged_in: true, plan: Some(plan.into()), ..AgentAccount::default() }
}

#[tokio::test]
async fn models_a_plan_runs_on_usage_credits_follow_the_switch_and_the_login() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), Vec::new());
    let mut chat = idle_session(hub.now_ms());
    chat.session = Session { id: SessionId::from("codex-s"), agent: AgentKind::Codex, ..chat.session };
    store_of(&hub).insert_session(&chat, None).unwrap();
    let lookups = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&lookups);
    hub.set_preflight_stand_in(Some(Arc::new(move |_, _, _| {
        counted.fetch_add(1, Ordering::Relaxed);
        Ok(PreflightAnswer::Found { catalog: led_by_fable(), account: Some(login("Pro")) })
    })));
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;
    wait_answered(&hub, &preflight(ProviderName::LOCAL, Some("0.178.0"))).await;
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut watch = client.current().watch().await.unwrap();
    let mut current = watch.initial.clone();

    assert_eq!(listed(&current), ["opus"]);
    let started = for_a_start(&hub).await;
    assert_eq!(names(&started), ["opus"]);
    assert_eq!(started.initial().unwrap().model.as_str(), "opus", "a hidden default gives way to one that's offered");

    let launched = async |plan, after_ms| {
        let at = hub.now_ms() + after_ms;
        hub.launched_under(&SessionId::from("codex-s"), login(plan), at).await.unwrap();
    };
    for (step, offered) in [("on", &EVERY[..]), ("off", &["opus"]), ("Max", &EVERY), ("Pro", &["opus"])] {
        match step {
            "on" | "off" => hub.set_test_switch(Switch::UsageCreditModels, step == "on").await,
            "Max" => launched("Max", 10_000).await,
            _ => launched("Pro", 20_000).await,
        }
        assert_eq!(names(&for_a_start(&hub).await), offered, "{step}");
        waiting::task::for_signal("the pickers' list to follow", async {
            while listed(&current) != offered {
                match watch.next().await.unwrap() {
                    Update::Replace(next) => current = next,
                    Update::Value(change) => current.apply(change, current.through.get() + 1).unwrap(),
                    Update::Progress => {}
                }
            }
        })
        .await;
    }
    assert_eq!(lookups.load(Ordering::Relaxed), 1, "the agent isn't asked again for either");
}
