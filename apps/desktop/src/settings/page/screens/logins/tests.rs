use std::rc::Rc;

use client_core::records::{HubRecords, Snapshot};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, IntoElement, Pixels, Render, TestAppContext, Window, px};
use protocol::client::account_limits::Heard;
use protocol::fixtures::{account, claude_default};
use protocol::model::{Account, AgentKind, HeldLogin, Records};

use super::{AgentAction, AgentPage, Agents, Login};

struct Accounts {
    records: Snapshot,
    agent: AgentKind,
    width: Pixels,
    page: AgentPage,
    actions: Vec<AgentAction>,
}

fn logins(ids: &[&str]) -> Snapshot {
    let accounts = ids
        .iter()
        .map(|&id| Account {
            login_agent: Some(AgentKind::Claude),
            name: Some(id.into()),
            held_login: Some(HeldLogin { connected_at_ms: 0, ends_at_ms: None }),
            ..account(id)
        })
        .collect();
    let mut records = HubRecords::default();
    records.apply_list(Records { accounts, ..Records::default() });
    records.snapshot()
}

impl Render for Accounts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let agents = agents::descriptions();
        let page = Agents {
            records: &self.records,
            limits: &Heard::default(),
            agents: &agents,
            agent: self.agent,
            machines: &[],
            defaults: &[claude_default(&"work".into())],
            page: &self.page,
            local: true,
            skip_checks: Some(false),
            credit_models: Some(false),
            codex_apps: Some(false),
            now_ms: 1_793_545_200_000,
            disabled: false,
            handle: Rc::new(move |action, _, cx| {
                this.update(cx, |view, cx| {
                    if let AgentAction::Open(page) = &action {
                        view.page = page.clone();
                    }
                    view.actions.push(action);
                    cx.notify();
                })
                .unwrap();
            }),
        };
        page.draw(self.width, None, window, cx)
    }
}

#[gpui_kit::test]
fn renewing_another_login_and_opening_settings_leave_the_default_alone(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, _| {
        look::Combination::COMPUTER.give_to(window);
        Accounts {
            records: logins(&["work", "personal"]),
            agent: AgentKind::Claude,
            width: px(980.0),
            page: AgentPage::List,
            actions: Vec::new(),
        }
    });
    cx.run_until_parked();
    for button in ["account-personal", "renew", "preferences", "credit-models", "skip-checks", "local-installation"] {
        cx.update(|window, cx| window.click(button, cx));
        cx.run_until_parked();
    }
    cx.update(|_, cx| {
        let actions = &view.read(cx).actions;
        assert!(
            matches!(actions.as_slice(), [
            AgentAction::Open(AgentPage::Login(Login::Hub(selected))),
            AgentAction::Renew(renewed),
            AgentAction::Open(AgentPage::Settings),
            AgentAction::CreditModels(true),
            AgentAction::SkipChecks(true),
            AgentAction::Installation(AgentKind::Claude),
        ] if selected.as_str() == "personal" && renewed == selected),
            "{actions:?}"
        );
    });
}

#[gpui_kit::test]
fn one_login_opens_from_the_list_when_narrow_and_beside_it_when_wide(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, _| {
        look::Combination::COMPUTER.give_to(window);
        Accounts {
            records: logins(&["work"]),
            agent: AgentKind::Claude,
            width: px(496.0),
            page: AgentPage::List,
            actions: Vec::new(),
        }
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(window.find_all("renew").is_empty());
        window.click("account-work", cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find_all("renew").len(), 1);
        assert!(window.find_all("account-work").is_empty());
        window.click("all-logins", cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find_all("account-work").len(), 1);
        assert!(window.find_all("renew").is_empty());
        view.update(cx, |view, cx| {
            view.width = px(980.0);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find_all("account-work").len(), 1);
        assert_eq!(window.find_all("renew").len(), 1);
        window.click("preferences", cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find_all("skip-checks").len(), 1);
        assert!(window.find_all("all-logins").is_empty());
        view.update(cx, |view, cx| {
            view.records = logins(&["work", "personal"]);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, _| {
        assert_eq!(window.find_all("skip-checks").len(), 1);
        assert_eq!(window.find_all("account-personal").len(), 1);
    });
}

#[gpui_kit::test]
fn codex_settings_offers_codex_apps_even_before_a_hub_login_is_connected(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, _| {
        look::Combination::COMPUTER.give_to(window);
        Accounts {
            records: logins(&[]),
            agent: AgentKind::Codex,
            width: px(980.0),
            page: AgentPage::List,
            actions: Vec::new(),
        }
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find_all("preferences").len(), 1);
        window.click("preferences", cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find_all("codex-apps").len(), 1);
        assert!(window.find_all("skip-checks").is_empty());
        assert!(window.find_all("credit-models").is_empty());
        window.click("codex-apps", cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let actions = &view.read(cx).actions;
        assert!(
            matches!(actions.as_slice(), [AgentAction::Open(AgentPage::Settings), AgentAction::CodexApps(true)]),
            "{actions:?}"
        );
    });
}
