use std::rc::Rc;

use client_core::records::Snapshot;
use client_ui::{CommandHandle, use_subscription};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, TestSupportExt as _, Window,
    div,
};
use protocol::client::account_limits::AccountLimitsClient;
use protocol::client::providers::Configurations;
use protocol::client::switches::{HubSwitchesClient, Switch, Switches};
use protocol::model::AgentKind;

use super::super::machine_info::Machine;
use super::super::panel::Closes;
use super::super::screens::{AccountForm, AgentAction, AgentPage, Agents, Login, MachineLogin, ProviderPage};
use super::super::{Asking, Body, ModelPage, OfHub, Page, PageId, Within};
use super::choosing::Choice;
use super::kept::{Form, Kept, To};
use super::{row, words};

pub(in super::super) fn page(hub: &OfHub, switches: Option<(Option<client_core::Round>, Switches)>) -> Page {
    let switches = switches.and_then(|(round, s)| round.map(|round| (round, s)));
    let (records, asking) = (hub.records.clone(), hub.asking.clone());
    let draw = Box::new(move |within: &Within| {
        AgentsPage { switches, records: records.clone(), asking: asking.clone(), within: within.clone() }
            .into_any_element()
    });
    let body = Body::Own { about: words::ABOUT, draw };
    Page { id: PageId::Agents, name: "Agents".into(), icon: Lucide::Bot, body }
}

#[derive(IntoElement)]
struct AgentsPage {
    switches: Option<(client_core::Round, Switches)>,
    pub(super) records: Snapshot,
    pub(super) asking: Option<Asking>,
    pub(super) within: Within,
}

impl RenderOnce for AgentsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(PageId::Models(page)) = self.within.chosen.read(cx).clone() {
            return page.draw(&self.within, &self.records, self.asking.as_ref(), window, cx);
        }
        let key = format!("agents-{}", self.within.chosen.entity_id());
        let machine = Machine::read(&key, self.asking.as_ref().map(|a| &a.hub), window, cx);
        let kept = window.use_keyed_state(key, cx, |_, cx| Kept::new(cx));
        let now_ms = look::now_ms(cx);
        let records = &self.records;
        let providers = self.within.configurations(records, window, cx).ok().map(|list| list.value);
        let limits = format!("account-limits-{}", self.within.chosen.entity_id());
        let limits =
            use_subscription(limits, &self.within.linked, |api: AccountLimitsClient| api.heard(), window, cx).heard();
        let changes_at_ms = row::changes_at_ms(&limits, records.accounts(), now_ms, look::next_day_at_ms(now_ms, cx));
        let agents = records.agents().named().cloned().collect::<Vec<_>>();
        let target = kept.clone();
        let within = self.within.clone();
        let snapshot = records.clone();
        let round = self.switches.map(|(round, _)| round);
        let handle = Rc::new(move |action, window: &mut Window, cx: &mut App| {
            target.update(cx, |state, cx| state.act(action, round, &snapshot, &within, window, cx));
        });
        kept.update(cx, |state, cx| {
            state.drawn(self.asking, self.within.focus.clone(), changes_at_ms, cx);
            let agent = state
                .agent
                .filter(|kind| agents.iter().any(|a| a.kind == *kind))
                .unwrap_or_else(|| records.agents().for_new_chat());
            let machine = machine.read(cx);
            let info = machine.info.as_ref();
            let (form, error, busy) = state.form(machine.error.clone(), cx);
            let page = page_holder(&kept, state, form.as_ref(), &self.within);
            let view = Agents {
                records,
                limits: &limits,
                agents: &agents,
                agent,
                machines: &machine_logins(providers.as_deref(), info),
                defaults: records.hub_settings().and_then(|s| s.account_defaults.as_deref()).unwrap_or_default(),
                page: &state.page,
                // Goes at client protocol 7. On 6, machine info signals both CLI choice and Claude-only checks.
                local: info.is_some() && providers.as_ref().is_some_and(|l| l.items.iter().any(|p| p.name.is_local())),
                skip_checks: info.and(self.switches).and_then(|(_, s)| s.allow_asked_in_full_access),
                codex_apps: self.switches.and_then(|(_, s)| s.codex_apps_on),
                now_ms,
                disabled: !state.can_ask() || busy,
                handle,
            };
            let area = if agent == AgentKind::Codex { "plan" } else { "accounts" };
            page.test_support()
                .children(error.map(|why| super::super::panel::refusal(area, why, window, cx)))
                .child(view.draw(self.within.width, form, window, cx))
        })
        .into_any_element()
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
        round: Option<client_core::Round>,
        records: &Snapshot,
        within: &Within,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = self.agent.unwrap_or_else(|| records.agents().for_new_chat());
        let sign_in = records.agents().of(agent).and_then(|a| a.sign_in);
        let set_switch = |kind, switch, enabled| {
            if agent == kind
                && let Some((asking, round)) = self.asking.as_ref().zip(round)
            {
                drop(asking.hub.send_on(round, |api: HubSwitchesClient| api.set(switch, enabled)));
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
            AgentAction::Models => within.show_page(PageId::Models(ModelPage::All), window, cx),
            AgentAction::Installation(kind) => {
                within.open_provider(ProviderPage::Installations(Some(kind)), window, cx);
            }
            AgentAction::ChooseDefault(id) => self.choose_default(agent, Choice::Account(id), cx),
            AgentAction::Automatic => self.choose_default(agent, Choice::Automatic, cx),
            AgentAction::SkipChecks(enabled) => set_switch(AgentKind::Claude, Switch::AllowAskedInFullAccess, enabled),
            AgentAction::CodexApps(enabled) => set_switch(AgentKind::Codex, Switch::CodexApps, enabled),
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
