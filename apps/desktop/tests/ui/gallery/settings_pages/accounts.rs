#![cfg(test)]
use std::rc::Rc;

use client_core::records::Snapshot;
use client_ui::chatgpt::Panel;
use desktop::settings_pages::{AccountForm, AgentPage, Agents, Login, MachineLogin};
use gpui_kit::component::input::InputState;
use gpui_kit::{Context, IntoElement, Render, Window};
use protocol::model::{Account, AgentKind, Reserve};
use test_hub::{HOUR_MS, NOW_MS};

use super::super::worlds;
use super::picture::{draw, snapshot};

#[derive(Clone, Copy)]
enum Edit {
    Token,
    Reserve,
    Plan(Panel<'static>),
}

struct Logins {
    records: Snapshot,
    agent: AgentKind,
    page: AgentPage,
    edit: Option<Edit>,
    machines: Vec<MachineLogin>,
}

impl Render for Logins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let token = window.use_keyed_state("token", cx, |window, cx| {
            InputState::new(window, cx).masked(true).default_value("made-up-token")
        });
        let name = window
            .use_keyed_state("name", cx, |window, cx| InputState::new(window, cx).default_value("Build machines"));
        let form = self.edit.map(|edit| match edit {
            Edit::Token => {
                AccountForm::Token { token: &token, name: (self.page == AgentPage::Connect).then_some(&name) }
            }
            Edit::Reserve => AccountForm::Reserve(Reserve::new(25)),
            Edit::Plan(plan) => AccountForm::ChatGpt(plan),
        });
        let agents = agents::descriptions();
        let defaults = self.records.hub_settings().and_then(|s| s.account_defaults.as_deref()).unwrap_or_default();
        let page = Agents {
            records: &self.records,
            agents: &agents,
            agent: self.agent,
            machines: &self.machines,
            defaults,
            page: &self.page,
            local: true,
            skip_checks: Some(false),
            codex_apps: Some(false),
            now_ms: NOW_MS,
            disabled: false,
            handle: Rc::new(|_, _, _| {}),
        };
        page.draw(window.viewport_size().width - look::Space::XXLarge.size() * 2.0, form, window, cx)
    }
}

fn local(agent: AgentKind) -> MachineLogin {
    MachineLogin {
        agent,
        provider: "local".into(),
        instance: "computer".into(),
        machine: "Local".into(),
        email: Some("ada@example.com".into()),
        method: Some("Claude account".into()),
        plan: Some("Max".into()),
        last_seen_ms: NOW_MS - 20 * HOUR_MS,
        account: Some("claude-0000000000000000".into()),
    }
}

fn claude() -> Logins {
    let hub = worlds::reserves();
    let mut records = hub.connect("accounts").unwrap().records().unwrap();
    let personal = records.accounts.iter_mut().find(|a| a.id.as_str() == "claude-login-0002").unwrap();
    let held = personal.held_login.as_mut().unwrap();
    held.connected_at_ms = NOW_MS - 356 * 24 * HOUR_MS;
    held.ends_at_ms = Some(NOW_MS + 9 * 24 * HOUR_MS);
    Logins {
        records: snapshot(records),
        agent: AgentKind::Claude,
        page: AgentPage::List,
        edit: None,
        machines: vec![local(AgentKind::Claude)],
    }
}

#[test]
fn the_account_list_and_its_settings_at_each_width() {
    let mut differences = Vec::new();
    let personal = AgentPage::Login(Login::Hub("claude-login-0002".into()));
    for (name, width, page, edit) in [
        ("accounts", 1032.0, AgentPage::List, None),
        ("accounts-medium", 764.0, AgentPage::List, None),
        ("accounts-small", 560.0, AgentPage::List, None),
        ("account-renew", 560.0, personal.clone(), Some(Edit::Token)),
        ("account-reserve", 1032.0, personal, Some(Edit::Reserve)),
        ("account-connect", 1032.0, AgentPage::Connect, Some(Edit::Token)),
        ("account-settings", 1032.0, AgentPage::Settings, None),
        ("account-settings-small", 560.0, AgentPage::Settings, None),
        ("machine-login", 1032.0, AgentPage::Login(Login::Machine("local".into(), "computer".into())), None),
    ] {
        differences.extend(draw(name, width, 820.0, Logins { page, edit, ..claude() }));
    }
    spec_screens::report(&differences);
}

#[test]
fn the_first_login_an_unavailable_default_and_a_long_list() {
    let mut differences = Vec::new();
    let mut list = worlds::accounts().connect("long list").unwrap().records().unwrap();
    let first = list.accounts.iter().find(|a| a.name.as_deref() == Some("Work")).unwrap().clone();
    for n in 0..10 {
        list.accounts.push(Account {
            id: format!("other-{n}").into(),
            name: Some(format!("International infrastructure and build automation {n}")),
            ..first.clone()
        });
    }
    differences.extend(draw("many-accounts", 1032.0, 690.0, Logins { records: snapshot(list), ..claude() }));
    let automatic = worlds::automatic().connect("automatic").unwrap().records().unwrap();
    differences.extend(draw(
        "automatic",
        1032.0,
        820.0,
        Logins { records: snapshot(automatic), page: AgentPage::Settings, ..claude() },
    ));
    let mut blocked = worlds::accounts().connect("expired").unwrap().records().unwrap();
    blocked.hub_settings.as_mut().unwrap().account_defaults.as_mut().unwrap()[0].account = "claude-login-0003".into();
    differences.extend(draw(
        "expired-default",
        1032.0,
        820.0,
        Logins { records: snapshot(blocked), page: AgentPage::Settings, ..claude() },
    ));
    let mut empty = worlds::none_found().connect("empty").unwrap().records().unwrap();
    empty.accounts.clear();
    empty.hub_settings.as_mut().unwrap().account_defaults = Some(vec![]);
    differences.extend(draw(
        "before-connecting",
        925.0,
        455.0,
        Logins { records: snapshot(empty), machines: vec![], ..claude() },
    ));
    spec_screens::report(&differences);
}

#[test]
fn one_login_uses_the_same_list_and_details_as_several() {
    let mut differences = Vec::new();
    let records = snapshot(worlds::none_found().connect("single").unwrap().records().unwrap());
    let work = AgentPage::Login(Login::Hub("claude-login-0001".into()));
    for (name, width, page) in [
        ("one-login", 1032.0, AgentPage::List),
        ("one-login-medium", 925.0, AgentPage::List),
        ("one-login-small", 560.0, AgentPage::List),
        ("one-login-open", 560.0, work),
        ("one-login-settings", 1032.0, AgentPage::Settings),
    ] {
        let view = Logins { records: records.clone(), agent: AgentKind::Claude, page, edit: None, machines: vec![] };
        differences.extend(draw(name, width, 660.0, view));
    }
    spec_screens::report(&differences);
}

#[test]
fn codex_sign_in_and_renewal() {
    let mut differences = Vec::new();
    let hub = worlds::with_plan();
    let mut list = hub.connect("plans").unwrap().records().unwrap();
    for (name, panel) in [
        ("chatgpt-first", Panel::Connect),
        ("chatgpt-browser", Panel::Waiting),
        ("chatgpt-declined", Panel::Declined),
        ("chatgpt-connected", Panel::Confirm("ada@example.com")),
        ("chatgpt-renew", Panel::Renew("ada@example.com")),
    ] {
        let mut state = list.clone();
        let page = if matches!(panel, Panel::Renew(_)) {
            AgentPage::Login(Login::Hub("codex-login-0001".into()))
        } else {
            state.accounts.retain(|a| a.login_agent != Some(AgentKind::Codex));
            state
                .hub_settings
                .as_mut()
                .unwrap()
                .account_defaults
                .as_mut()
                .unwrap()
                .retain(|d| d.agent != AgentKind::Codex);
            AgentPage::Connect
        };
        let view = Logins {
            records: snapshot(state),
            agent: AgentKind::Codex,
            page,
            edit: Some(Edit::Plan(panel)),
            machines: vec![],
        };
        differences.extend(draw(name, 872.0, 600.0, view));
    }
    let plan = list.accounts.iter().find(|a| a.login_agent == Some(AgentKind::Codex)).unwrap().clone();
    list.accounts.push(Account { id: "codex-login-0002".into(), name: Some("studio@example.com".into()), ..plan });
    let view = Logins {
        records: snapshot(list),
        agent: AgentKind::Codex,
        page: AgentPage::List,
        edit: None,
        machines: vec![],
    };
    let codex = Logins {
        records: view.records.clone(),
        agent: AgentKind::Codex,
        page: AgentPage::Settings,
        edit: None,
        machines: vec![],
    };
    differences.extend(draw("codex-accounts", 1032.0, 535.0, view));
    differences.extend(draw("codex-settings", 1032.0, 535.0, codex));
    spec_screens::report(&differences);
}

#[test]
fn machine_logins_keep_their_identity_even_when_the_emails_match() {
    let mut machines = Vec::new();
    for (i, (machine, email, method)) in [
        ("Local", Some("ada@example.com"), None),
        ("Linux sandbox · build-02", Some("ada@example.com"), None),
        ("Linux sandbox · test-03", None, Some("Gemini API key")),
        ("Studio", None, None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut item = local(AgentKind::Antigravity);
        if i > 0 {
            item.provider = "remote".into();
        }
        item.instance = format!("machine-{i}").into();
        item.machine = machine.into();
        item.email = email.map(String::from);
        item.method = method.map(String::from);
        item.last_seen_ms -= i64::try_from(i).unwrap() * 24 * HOUR_MS;
        machines.push(item);
    }
    let view = Logins { agent: AgentKind::Antigravity, machines, ..claude() };
    spec_screens::report(&draw("machine-logins-small", 560.0, 665.0, view));
}
