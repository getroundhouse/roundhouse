use gpui_kit::TestAppContext;
use protocol::fixtures::limits::share;
use protocol::model::Account;
use protocol::model::limits::{A_WEEK, FIVE_HOURS, Limit};
use test_hub::NOW_MS;

use super::agents::{id, says, to_agents};
use super::made_up::{DAY_MS, added, holding_logins};
use crate::support::Ui;

const HOUR_MS: i64 = 60 * 60 * 1000;

fn work_and_workstation() -> (Account, Account) {
    let work = added("claude-login-0001", "Work", 200 * DAY_MS);
    let workstation =
        Account { used_at_ms: Some(NOW_MS - HOUR_MS), ..added("claude-login-0002", "Workstation", 300 * DAY_MS) };
    (work, workstation)
}

fn workstations_limits() -> Vec<Limit> {
    vec![share(FIVE_HOURS, 29, NOW_MS + 2 * HOUR_MS), share(A_WEEK, 4, NOW_MS + 3 * DAY_MS)]
}

#[gpui_kit::test]
fn opening_another_login_keeps_its_usage_beside_the_list(cx: &mut TestAppContext) {
    let (work, used) = work_and_workstation();
    let hub = holding_logins(vec![work.clone(), used.clone()]);
    hub.hear_limits("claude-login-0002", workstations_limits());
    let mut ui = Ui::open_on(cx, &hub);
    to_agents(&mut ui);
    assert!(ui.has(id("details", &work.id)));
    ui.wait("the week its agent heard of", |ui| says(ui, &used.id).contains("96% left this week"));
    ui.click(id("account", &used.id));
    ui.hover("settings-page-agents");
    assert!(ui.has(id("details", &used.id)));
    assert!(!ui.has(id("details", &work.id)));
    assert!(ui.has("reserve"));
}
