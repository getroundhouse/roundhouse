use std::rc::Rc;

use client_core::records::Snapshot;
use client_ui::{CommandHandle, use_subscription};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, TestSupportExt as _, Window,
    div,
};
use protocol::client::providers::Configurations;
use protocol::model::AgentKind;

use super::super::hub_lists::{Preference, Switches};
use super::super::panel::Closes;
use super::super::screens::{AccountForm, AgentAction, AgentPage, Agents, Login, MachineLogin, ProviderPage};
use super::super::{Asking, Body, OfHub, Page, PageId, Within};
use super::choosing::Choice;
use super::kept::{Form, Kept, To};
use super::{row, words};

pub(in super::super) fn page(hub: &OfHub, switches: Option<&Switches>) -> Page {
    let preferences = Preferences {
        skip_checks: switches.and_then(|s| s.skip_checks.clone()),
        credit_models: switches.and_then(|s| s.credit_models.clone()),
        codex_apps: switches.and_then(|s| s.codex_apps.clone()),
    };
    let (records, asking) = (hub.records.clone(), hub.asking.clone());
    let draw = Box::new(move |within: &Within| {
        AgentsPage {
            preferences: preferences.clone(),
            records: records.clone(),
            asking: asking.clone(),
            within: within.clone(),
        }
        .into_any_element()
    });
    let body = Body::Own { about: words::ABOUT, draw };
    Page { id: PageId::Agents, name: "Agents".into(), icon: Lucide::Bot, body }
}

#[derive(Clone)]
struct Preferences {
    skip_checks: Option<Preference>,
    credit_models: Option<Preference>,
    codex_apps: Option<Preference>,
}

impl Preferences {
    fn statuses<'a>(&self, agent: AgentKind, cx: &'a App) -> impl Iterator<Item = &'a client_core::CommandStatus> {
        let preferences = match agent {
            AgentKind::Claude => [self.skip_checks.as_ref(), self.credit_models.as_ref()],
            AgentKind::Codex => [self.codex_apps.as_ref(), None],
            AgentKind::Antigravity | AgentKind::Unknown => [None, None],
        };
        preferences.map(|p| p.map(|p| p.save.status(cx))).into_iter().flatten()
    }
}

#[derive(IntoElement)]
struct AgentsPage {
    preferences: Preferences,
    pub(super) records: Snapshot,
    pub(super) asking: Option<Asking>,
    pub(super) within: Within,
}

impl RenderOnce for AgentsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = format!("agents-{}", self.within.chosen.entity_id());
        let machine = self.within.machine_info("agents", window, cx);
        let kept = window.use_keyed_state(key, cx, |_, cx| Kept::new(cx));
        let now_ms = look::now_ms(cx);
        let records = &self.records;
        let providers = self.within.configurations(records, window, cx).ok().map(|list| list.value);
        let limits = format!("account-limits-{}", self.within.chosen.entity_id());
        let limits = use_subscription(limits, self.within.limits.heard(), window, cx).heard();
        let changes_at_ms = row::changes_at_ms(&limits, records.accounts(), now_ms, look::next_day_at_ms(now_ms, cx));
        let agents = records.agents().named().cloned().collect::<Vec<_>>();
        let target = kept.clone();
        let within = self.within.clone();
        let snapshot = records.clone();
        let preferences = self.preferences.clone();
        let handle = Rc::new(move |action, window: &mut Window, cx: &mut App| {
            target.update(cx, |state, cx| state.act(action, &preferences, &snapshot, &within, window, cx));
        });
        kept.update(cx, |state, cx| {
            state.drawn(self.asking, self.within.focus.clone(), changes_at_ms, cx);
            let agent = state
                .agent
                .filter(|kind| agents.iter().any(|a| a.kind == *kind))
                .unwrap_or_else(|| records.agents().for_new_chat());
            let info = machine.query.read(cx).ready();
            let (form, mut error, mut busy) = state.form(machine.error(cx), cx);
            if state.page == AgentPage::Settings {
                for status in self.preferences.statuses(agent, cx) {
                    busy |= status.is_waiting();
                    error = status.failure().map(str::to_owned).or(error);
                }
            }
            let page = page_holder(&kept, state, form.as_ref(), &self.within);
            let view = Agents {
                records,
                limits: &limits,
                agents: &agents,
                agent,
                machines: &machine_logins(providers.as_deref(), info),
                defaults: records.hub_settings().and_then(|s| s.account_defaults.as_deref()).unwrap_or_default(),
                page: &state.page,
                local: info.is_some() && providers.as_ref().is_some_and(|l| l.items.iter().any(|p| p.name.is_local())),
                skip_checks: info.and(self.preferences.skip_checks.as_ref()).map(|s| s.on),
                credit_models: info.and(self.preferences.credit_models.as_ref()).map(|s| s.on),
                codex_apps: self.preferences.codex_apps.as_ref().map(|s| s.on),
                now_ms,
                disabled: !state.can_ask() || busy,
                handle,
            };
            let area = if agent == AgentKind::Codex { "plan" } else { "accounts" };
            page.test_support()
                .children(error.map(|why| super::super::panel::refusal(area, why, window, cx)))
                .child(view.draw(self.within.width, form, window, cx))
        })
    }
}

fn page_holder(
    kept: &gpui_kit::Entity<Kept>,
    state: &Kept,
    form: Option<&AccountForm<'_>>,
    within: &Within,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let mut page = div().id(match form {
        Some(AccountForm::Reserve(_)) => "reserve-panel",
        Some(_) => "accounts-panel",
        None => "agent-logins",
    });
    if form.is_some() {
        let cancel = kept.clone();
        within.open_panel.drawn(&Closes::new(move |window, cx| {
            cancel.update(cx, |state, cx| state.cancel(window, cx));
        }));
    }
    if let Some(panel) = &state.panel {
        let target = kept.clone();
        let scroll = within.scroll.clone();
        page = page.track_focus(&panel.focus).on_prepaint(move |bounds, window, cx| {
            target.update(cx, |state, _| state.laid_out(bounds, &scroll, window));
        });
    }
    page
}

fn machine_logins(
    providers: Option<&Configurations>,
    info: Option<&protocol::client::machines::MachineInfo>,
) -> Vec<MachineLogin> {
    info.into_iter()
        .flat_map(|m| &m.logins)
        .map(|m| {
            let machine = if m.provider.is_local() {
                info.map_or("Local", |i| &i.name).to_owned()
            } else {
                let label = crate::names::provider(providers, &m.provider);
                format!("{label} · {}", m.machine)
            };
            MachineLogin {
                agent: m.agent,
                provider: m.provider.clone(),
                instance: m.instance.clone(),
                machine,
                email: m.identity.email.clone(),
                method: m.identity.login.clone(),
                plan: m.identity.plan.clone(),
                last_seen_ms: m.read_at_ms,
                account: m.identity.id.clone(),
            }
        })
        .collect()
}

impl Kept {
    fn form(&self, machine_error: Option<String>, cx: &App) -> (Option<AccountForm<'_>>, Option<String>, bool) {
        let choosing = self.choosing.status(cx);
        let mut error = choosing.failure().map(str::to_owned).or(machine_error);
        if let AgentPage::Login(Login::Hub(id)) = &self.page
            && let Some(why) = self.not_disconnected(id)
        {
            error = Some(why.to_owned());
        }
        let mut busy = choosing.is_waiting();
        let form = if let Some(panel) = &self.panel {
            error = panel.refused.clone().or(error);
            Some(match &panel.form {
                Form::Paste { token, name, connecting } => {
                    busy |= connecting.is_some();
                    AccountForm::Token { token: &token.input, name: name.as_ref().map(|n| &n.input) }
                }
                Form::ChatGpt(plan) => AccountForm::ChatGpt(plan.view(&panel.to)),
            })
        } else if let Some(reserve) = &self.reserving {
            let saving = reserve.save.status(cx);
            busy |= saving.is_waiting();
            error = saving.failure().map(str::to_owned).or(error);
            Some(AccountForm::Reserve(reserve.chosen))
        } else {
            None
        };
        (form, error, busy)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reserving.is_some() {
            self.save_reserve(window, cx);
        } else if matches!(self.panel.as_ref().map(|p| &p.form), Some(Form::ChatGpt(_))) {
            self.sign_in(cx);
        } else {
            self.connect(window, cx);
        }
    }

    fn act(
        &mut self,
        action: AgentAction,
        preferences: &Preferences,
        records: &Snapshot,
        within: &Within,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = self.agent.unwrap_or_else(|| records.agents().for_new_chat());
        let sign_in = records.agents().of(agent).and_then(|a| a.sign_in);
        let set_switch = |kind, setting: Option<&Preference>, on, cx: &mut App| {
            if agent == kind
                && self.can_ask()
                && let Some(setting) = setting
            {
                setting.set(on, cx);
            }
        };
        match action {
            AgentAction::Select(kind) => {
                self.cancel(window, cx);
                self.agent = Some(kind);
                self.page = AgentPage::List;
                self.choosing = CommandHandle::new(cx);
            }
            AgentAction::Open(page) => {
                self.cancel(window, cx);
                if page == AgentPage::Connect {
                    self.open(agent, sign_in, To::New, window, cx);
                }
                self.page = page;
            }
            AgentAction::Installation(kind) => {
                within.open_provider(ProviderPage::Installations(Some(kind)), window, cx);
            }
            AgentAction::ChooseDefault(id) => self.choose_default(agent, Choice::Account(id), cx),
            AgentAction::Automatic => self.choose_default(agent, Choice::Automatic, cx),
            AgentAction::SkipChecks(on) => set_switch(AgentKind::Claude, preferences.skip_checks.as_ref(), on, cx),
            AgentAction::CreditModels(on) => set_switch(AgentKind::Claude, preferences.credit_models.as_ref(), on, cx),
            AgentAction::CodexApps(on) => set_switch(AgentKind::Codex, preferences.codex_apps.as_ref(), on, cx),
            AgentAction::Renew(id) => {
                if let Some(account) = records.account(&id) {
                    let name = crate::names::called(records, account);
                    self.page = AgentPage::Login(Login::Hub(id.clone()));
                    self.open(agent, sign_in, To::Account { id, name }, window, cx);
                }
            }
            AgentAction::Disconnect(id) => {
                if let Some(account) = records.account(&id) {
                    let name = crate::names::called(records, account);
                    self.page = AgentPage::Login(Login::Hub(id.clone()));
                    self.ask_to_disconnect(id, &name, sign_in, window, cx);
                }
            }
            AgentAction::Reserve(id) => {
                if let Some(account) = records.account(&id) {
                    self.page = AgentPage::Login(Login::Hub(id));
                    self.open_reserving(account, cx);
                }
            }
            AgentAction::PreviewReserve(choice) => self.choose_reserve(choice, cx),
            AgentAction::Cancel => self.cancel(window, cx),
            AgentAction::Submit => self.submit(window, cx),
        }
        cx.notify();
    }
}
