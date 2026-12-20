use protocol::client::account_limits::{AccountLimits, Heard};
use rrpc::{Context, Feed, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::Hub;
use crate::store::Scan;

impl AccountLimits for Service {
    async fn heard(&self, cx: Context) -> Result<Feed<Heard, Heard>> {
        self.list(cx, self.hub.limit_changes()).await
    }
}

impl List for Heard {
    type Change = Self;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        hub.limits_heard(scan).await.map(|heard| (heard, None)).map_err(|e| failure(e.code))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    /// A relist follows only a change a client is told of, so one that reads the same has nothing to send.
    fn changes(&self, next: &Self) -> Option<Self> {
        (self.accounts != next.accounts).then(|| next.clone())
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::account_limits::AccountLimitsClient;
    use protocol::model::{LimitWindow, ObservationKey, UsageLimit};
    use rrpc::Update;
    use tokio::time::timeout;

    use super::*;
    use crate::hub::heard_in_fixed_windows;
    use crate::hub::tests::hub_in;
    use crate::server::tests::WAIT;

    fn said(window: LimitWindow, used_percent: u8) -> UsageLimit {
        UsageLimit { window, model: None, used_percent, resets_at_ms: Some(9_000), heard_at_ms: None }
    }

    fn told(heard: &Heard, account: &str) -> Vec<(String, Option<u8>, Option<i64>)> {
        let limits = heard.of(&account.into()).0.iter();
        limits.map(|limit| (limit.id.to_string(), limit.left_percent(), limit.heard_at_ms)).collect()
    }

    #[tokio::test]
    async fn each_accounts_limits_follow_what_its_agents_hear_and_forget_and_the_same_again_tells_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = AccountLimitsClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
        let week = || heard_in_fixed_windows(&[said(LimitWindow::SevenDays, 40)]);
        let mut watch = api.heard().watch().await.unwrap();
        assert!(watch.initial.accounts.is_empty());

        hub.hear_limits("claude-1".into(), week(), false, 1_000).await;
        let Update::Value(first) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(told(&first, "claude-1"), [("seven_days".to_string(), Some(60), Some(1_000))]);
        assert!(told(&first, "codex-1").is_empty());

        hub.hear_limits("claude-1".into(), week(), false, 2_000).await;
        let five_hours = heard_in_fixed_windows(&[said(LimitWindow::FiveHours, 10)]);
        hub.hear_limits("claude-1".into(), five_hours, false, 3_000).await;
        let Update::Value(next) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(
            told(&next, "claude-1"),
            [("five_hours".to_string(), Some(90), Some(3_000)), ("seven_days".to_string(), Some(60), Some(2_000))]
        );
        assert!(next.through > first.through);

        let key = ObservationKey::AccountLimits { account: "claude-1".into() };
        hub.seed_observation_removed(key).await.unwrap();
        let Update::Value(gone) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert!(gone.accounts.is_empty());
    }
}
