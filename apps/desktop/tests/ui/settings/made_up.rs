#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::fixtures::{account, claude_default, github_account, observed};
use protocol::model::{Account, AgentKind, GithubAccount, HeldLogin, SessionStatus};
use test_hub::events::{finished_turn, first_turn, text, thought, user_prompt};
use test_hub::{NOW_MS, TestHub};

use super::agents::to_agents;
use crate::support::Ui;

pub(super) const DAY_MS: i64 = 24 * 60 * 60_000;

pub(super) fn thought_then_answered() -> TestHub {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let events = first_turn(
        user_prompt("Ponder it"),
        [thought("msg-1", "Weighing the levers"), text("msg-2", "first answer"), finished_turn(4, 0.01)],
    );
    hub.chat(&workspace, SessionStatus::Idle, events);
    hub
}

/// The hub goes with the test, so it's returned to be kept.
pub(super) fn in_a_workspace(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = thought_then_answered();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the answer", |ui| ui.assistant_text().contains("first answer"));
    (hub, ui)
}

pub(super) fn added(id: &str, name: &str, ends_in_ms: i64) -> Account {
    let ends_at_ms = NOW_MS + ends_in_ms;
    Account {
        name: Some(name.to_string()),
        login_agent: Some(AgentKind::Claude),
        held_login: Some(HeldLogin { connected_at_ms: ends_at_ms - 365 * DAY_MS, ends_at_ms: Some(ends_at_ms) }),
        ..account(id)
    }
}

/// The first account is Claude's default.
pub(super) fn holding_logins(accounts: Vec<Account>) -> TestHub {
    let hub = TestHub::new();
    let first = accounts[0].id.clone();
    for account in accounts {
        hub.accounts().add(&account);
    }
    hub.accounts().set_default(&claude_default(&first));
    hub
}

pub(super) fn with_ada(hub: &TestHub) -> GithubAccount {
    let ada = github_account("github-0001");
    hub.github().add_account(&ada);
    hub.observe(observed::username(ada.id.clone(), "ada"));
    hub.github().set_default(&ada.id);
    ada
}

/// Opens the app on the Agents page of Settings, once the hub has said what makes a login, so Connect account is on.
pub(super) fn in_agents_of(cx: &mut TestAppContext, hub: TestHub) -> (TestHub, Ui<'_>) {
    let mut ui = Ui::open_on(cx, &hub);
    to_agents(&mut ui);
    (hub, ui)
}
