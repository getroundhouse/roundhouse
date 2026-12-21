use std::time::Duration;

use protocol::model::{AgentKind, ModelListKey, ModelService, Rev};

use super::super::model_lists::{ASK_AGAIN_AFTER, Due, LookupState, ModelLists};
use super::preflight_key;

fn held(lists: &ModelLists, key: &ModelListKey, state: LookupState) {
    lists.set(key.clone(), state, Rev::new(1));
}

#[tokio::test(start_paused = true)]
async fn failed_refreshes_back_off_until_the_next_answer() {
    let lists = ModelLists::default();
    let key = ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: "plan".into() };
    for minutes in [1, 2, 4, 8, 16, 32, 60, 60, 1] {
        if minutes == 1 {
            held(&lists, &key, LookupState::Answered);
        }
        held(&lists, &key, LookupState::Asking);
        held(&lists, &key, LookupState::Failed("busy".into()));
        tokio::time::advance(Duration::from_mins(minutes).saturating_sub(Duration::from_secs(1))).await;
        assert!(matches!(lists.due(&key, false, true), Due::No(_)));
        assert_eq!(lists.due(&key, true, true), Due::Yes);
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(lists.due(&key, false, true), Due::Yes);
        assert!(matches!(lists.due(&key, false, false), Due::No(_)));
    }
}

#[tokio::test(start_paused = true)]
async fn due_schedules_answered_and_signed_out_lists_hourly_while_leaving_failures_to_retry() {
    let (key, signed_out) = (preflight_key(Some("0.170.0")), preflight_key(Some("0.171.0")));
    let asked = |lists: &ModelLists, k, again| matches!(lists.due(k, again, false), Due::Yes);

    let lists = ModelLists::default();
    let none = (asked(&lists, &key, false), asked(&lists, &key, true));
    held(&lists, &key, LookupState::Asking);
    let asking = (asked(&lists, &key, false), asked(&lists, &key, true));
    held(&lists, &key, LookupState::Failed("cli crashed".into()));
    let failing = (asked(&lists, &key, false), asked(&lists, &key, true));
    held(&lists, &key, LookupState::Answered);
    held(&lists, &signed_out, LookupState::Unavailable("Codex is not signed in on this machine".into()));
    let settled = (asked(&lists, &key, false), asked(&lists, &signed_out, false), asked(&lists, &signed_out, true));
    tokio::time::advance(ASK_AGAIN_AFTER).await;
    let old = (asked(&lists, &key, false), asked(&lists, &signed_out, false));

    assert_eq!(none, (true, true), "with no list");
    assert_eq!(asking, (false, false), "while asking already");
    assert_eq!(failing, (false, true), "once it failed without a saved catalog");
    assert_eq!(settled, (false, false, true), "freshly answered and freshly signed-out lists wait until due or asked");
    assert_eq!(old, (true, true), "both answered and signed-out ambient lists re-check after the hourly window");
}
