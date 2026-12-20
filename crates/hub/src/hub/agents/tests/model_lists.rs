use std::time::Duration;

use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, ModelService, Rev};

use super::super::discovery::Freshness;
use super::super::model_lists::{ASK_AGAIN_AFTER, Due, ModelLists};
use super::preflight_key;

fn held(lists: &ModelLists, key: &ModelListKey, lookup: ModelLookup, freshness: Freshness) {
    lists.set(ModelList { key: key.clone(), lookup, rev: Rev::new(1) }, freshness);
}

#[tokio::test(start_paused = true)]
async fn failed_refreshes_back_off_until_the_next_answer() {
    let lists = ModelLists::default();
    let key = ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: "plan".into() };
    for minutes in [1, 2, 4, 8, 16, 32, 60, 60, 1] {
        if minutes == 1 {
            held(&lists, &key, ModelLookup::Answered, Freshness::Periodic);
        }
        held(&lists, &key, ModelLookup::Asking, Freshness::Periodic);
        held(&lists, &key, ModelLookup::Failed { message: "busy".into() }, Freshness::Periodic);
        tokio::time::advance(Duration::from_mins(minutes).saturating_sub(Duration::from_secs(1))).await;
        assert!(matches!(lists.due(&key, Freshness::Periodic, false, true), Due::No(_)));
        assert_eq!(lists.due(&key, Freshness::Periodic, true, true), Due::Yes);
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(lists.due(&key, Freshness::Periodic, false, true), Due::Yes);
        assert!(matches!(lists.due(&key, Freshness::Periodic, false, false), Due::No(_)));
    }
}

#[tokio::test(start_paused = true)]
async fn due_follows_freshness_policy_rather_than_cli_version_presence() {
    let (periodic, pinned) = (preflight_key(Some("0.170.0")), preflight_key(Some("0.171.0")));
    let failed = ModelLookup::Failed { message: "logged out".into() };
    let asked = |lists: &ModelLists, key, freshness, again| matches!(lists.due(key, freshness, again, false), Due::Yes);

    let lists = ModelLists::default();
    let none =
        (asked(&lists, &periodic, Freshness::Periodic, false), asked(&lists, &periodic, Freshness::Periodic, true));
    held(&lists, &periodic, ModelLookup::Asking, Freshness::Periodic);
    let asking =
        (asked(&lists, &periodic, Freshness::Periodic, false), asked(&lists, &periodic, Freshness::Periodic, true));
    held(&lists, &periodic, failed, Freshness::Periodic);
    let failing =
        (asked(&lists, &periodic, Freshness::Periodic, false), asked(&lists, &periodic, Freshness::Periodic, true));
    held(&lists, &periodic, ModelLookup::Answered, Freshness::Periodic);
    held(&lists, &pinned, ModelLookup::Answered, Freshness::UntilKeyChanges);
    let answered =
        (asked(&lists, &periodic, Freshness::Periodic, false), asked(&lists, &periodic, Freshness::Periodic, true));
    tokio::time::advance(ASK_AGAIN_AFTER).await;
    let old = (
        asked(&lists, &periodic, Freshness::Periodic, false),
        asked(&lists, &pinned, Freshness::UntilKeyChanges, false),
    );
    let kept = ModelLists::default();
    let known = (
        kept.due(&pinned, Freshness::UntilKeyChanges, false, true),
        kept.due(&pinned, Freshness::UntilKeyChanges, true, true),
        kept.due(&periodic, Freshness::Periodic, false, true),
    );

    assert_eq!(none, (true, true), "with no list");
    assert_eq!(asking, (false, false), "while asking already");
    assert_eq!(failing, (false, true), "once it failed");
    assert_eq!(answered, (false, true), "once it answered");
    assert_eq!(old, (true, false), "once its list is old, for Periodic and UntilKeyChanges");
    assert_eq!(known, (Due::Known, Due::Yes, Due::Yes), "with a catalog the cache file kept, and no list");
}
