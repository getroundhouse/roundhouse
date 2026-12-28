use client_core::records::Snapshot;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Lined as _, Space, TabWidth, Typeset as _};
use navigation::click;
use protocol::client::account_limits::Heard;
use protocol::model::{
    Account, AccountDefault, AccountId, AgentDescription, AgentKind, InstanceId, ProviderName, Reserve,
};

use super::{AccountForm, Handle, layout, navigation};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
    Hub(AccountId),
    Machine(ProviderName, InstanceId),
}

pub struct MachineLogin {
    pub agent: AgentKind,
    pub provider: ProviderName,
    pub instance: InstanceId,
    pub machine: String,
    pub email: Option<String>,
    pub method: Option<String>,
    pub plan: Option<String>,
    pub last_seen_ms: i64,
    pub account: Option<AccountId>,
}

impl MachineLogin {
    pub(super) fn key(&self) -> Login {
        Login::Machine(self.provider.clone(), self.instance.clone())
    }

    pub(super) fn identity(&self) -> &str {
        self.email
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.method.as_deref().filter(|s| !s.trim().is_empty()))
            .unwrap_or("Signed in")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgentPage {
    #[default]
    List,
    Settings,
    Login(Login),
    Connect,
}

#[derive(Clone, Debug)]
pub enum AgentAction {
    Select(AgentKind),
    Open(AgentPage),
    Installation(AgentKind),
    ChooseDefault(AccountId),
    Automatic,
    SkipChecks(bool),
    CreditModels(bool),
    CodexApps(bool),
    Renew(AccountId),
    Disconnect(AccountId),
    Reserve(AccountId),
    PreviewReserve(Option<Reserve>),
    Cancel,
    Submit,
}

pub struct Agents<'a> {
    pub records: &'a Snapshot,
    pub limits: &'a Heard,
    pub agents: &'a [AgentDescription],
    pub agent: AgentKind,
    pub machines: &'a [MachineLogin],
    pub defaults: &'a [AccountDefault],
    pub page: &'a AgentPage,
    pub local: bool,
    pub skip_checks: Option<bool>,
    pub credit_models: Option<bool>,
    pub codex_apps: Option<bool>,
    pub now_ms: i64,
    pub disabled: bool,
    pub handle: Handle<AgentAction>,
}

pub(super) struct List<'a> {
    pub(super) agent: &'a AgentDescription,
    pub(super) hub: Vec<&'a Account>,
    pub(super) machines: Vec<&'a MachineLogin>,
    pub(super) default: Option<&'a AccountDefault>,
    pub(super) width: Pixels,
    pub(super) skip_checks: Option<bool>,
    pub(super) credit_models: Option<bool>,
    pub(super) codex_apps: Option<bool>,
}

impl List<'_> {
    fn is_empty(&self) -> bool {
        self.hub.is_empty() && self.machines.is_empty()
    }

    pub(super) fn beside(&self) -> bool {
        !self.is_empty() && layout::fits_beside_list(self.width)
    }

    pub(super) fn has_settings(&self) -> bool {
        self.skip_checks.or(self.credit_models).or(self.codex_apps).is_some() || !self.hub.is_empty()
    }

    pub(super) fn is_default(&self, a: &Account) -> bool {
        self.default.is_some_and(|d| !d.automatic && d.account == a.id)
    }

    fn active(&self, page: &AgentPage) -> Option<Login> {
        let mut items = self.hub.iter().map(|a| Login::Hub(a.id.clone())).chain(self.machines.iter().map(|m| m.key()));
        if let AgentPage::Login(id) = page
            && items.clone().any(|it| &it == id)
        {
            return Some(id.clone());
        }
        if self.beside() { items.next() } else { None }
    }
}

impl Agents<'_> {
    fn list(&self, width: Pixels) -> Option<List<'_>> {
        let agent = self.agents.iter().find(|a| a.kind == self.agent)?;
        let default = self.defaults.iter().find(|d| d.agent == self.agent);
        let mut hub = self.records.accounts().filter(|a| a.login_agent == Some(self.agent)).collect::<Vec<_>>();
        hub.sort_by_cached_key(|a| {
            (
                !default.is_some_and(|d| !d.automatic && d.account == a.id),
                a.held_login.is_none(),
                crate::names::called(self.records, a).to_lowercase(),
                &a.id,
            )
        });
        let mut machines = self.machines.iter().filter(|m| m.agent == self.agent).collect::<Vec<_>>();
        machines.sort_by_cached_key(|m| (!m.provider.is_local(), m.machine.to_lowercase(), &m.instance));
        let skip_checks = self.skip_checks.filter(|_| self.agent == AgentKind::Claude);
        let credit_models = self.credit_models.filter(|_| self.agent == AgentKind::Claude);
        let codex_apps = self.codex_apps.filter(|_| self.agent == AgentKind::Codex);
        Some(List { agent, hub, machines, default, width, skip_checks, credit_models, codex_apps })
    }

    pub fn draw(&self, width: Pixels, form: Option<AccountForm<'_>>, window: &mut Window, cx: &mut App) -> Div {
        let Some(list) = self.list(width) else { return v_flex().child(look::nothing_to_show("No agents available")) };
        let active = list.active(self.page);
        let prefs = self.page == &AgentPage::Settings && list.has_settings();
        let new = self.page == &AgentPage::Connect;
        let beside = list.beside();
        let max = if beside { layout::FORM + layout::LIST_WIDTH + Space::XXLarge.size() } else { layout::FORM };
        let mut page = layout::page(max);
        let back = || {
            look::button("all-logins", ButtonKind::Quiet, ControlSize::Regular, list.agent.name.clone())
                .icon(IconName::ArrowLeft)
                .on_click(self.open(AgentPage::List))
        };
        if !beside && (prefs || active.is_some() || new && !list.is_empty()) {
            let detail = self.detail(&list, active.as_ref(), form, window, cx);
            return page.gap(Space::XLarge).child(h_flex().child(back())).child(detail);
        }
        page = page.child(self.header(&list, form.is_some(), window));
        if !list.agent.accepts_login() {
            return page.child(self.machine_list(&list, window, cx));
        }
        let row = list.has_settings().then(|| self.preferences_row(&list, window, cx));
        if list.is_empty() {
            if new {
                return page.child(self.detail(&list, None, form, window, cx));
            }
            if let Some(row) = row {
                page = page.gap(Space::XLarge).child(div().line_under(cx).child(row));
            }
            let hint =
                "The first account you connect becomes the default for new chats. Existing chats keep their accounts.";
            let heading = format!("Connect a {} account", list.agent.name);
            return page.child(
                v_flex()
                    .gap(Space::Small)
                    .child(div().emphasis().child(heading))
                    .child(div().text_color(look::colors(cx).text_muted).child(hint)),
            );
        }
        if !beside {
            return page.gap(Space::XLarge).children(row).child(self.table(&list, window, cx));
        }
        let choice = active.as_ref().filter(|_| !prefs && !new);
        let choices = self.rail(&list, choice, window, cx);
        let detail = self.detail(&list, active.as_ref(), form, window, cx);
        page.child(navigation::split(row, choices, detail, None, (layout::LIST_WIDTH, px(296.0)), window, cx))
    }

    pub(super) fn open(&self, page: AgentPage) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + use<> {
        click(&self.handle, AgentAction::Open(page))
    }

    fn header(&self, list: &List<'_>, editing: bool, window: &Window) -> Div {
        let compact = list.width < px(550.0);
        let mut tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular);
        for a in self.agents.iter().filter(|a| a.kind != AgentKind::Unknown) {
            tabs = tabs.child(
                look::tab(a.kind.as_str(), a.name.clone(), TabWidth::Fits)
                    .showing(a.kind == self.agent)
                    .on_click(click(&self.handle, AgentAction::Select(a.kind))),
            );
        }
        let action = |id: &'static str, name: &'static str, icon, small: bool| {
            if small {
                look::icon_button(id, ButtonKind::Quiet, ControlSize::Regular, icon)
                    .accessibility_label(name)
                    .tooltip(name)
            } else {
                look::button(id, ButtonKind::Quiet, ControlSize::Regular, name).icon(icon)
            }
        };
        let install = || {
            action("local-installation", "Local installation", IconName::Server, list.width < px(480.0))
                .on_click(click(&self.handle, AgentAction::Installation(self.agent)))
        };
        if self.local && !compact {
            tabs = tabs.end(install());
        }
        let connect = list.agent.accepts_login() && !(self.page == &AgentPage::Connect && list.hub.is_empty());
        let button = || {
            look::button("accounts-connect", ButtonKind::Main, ControlSize::Regular, "Connect account")
                .icon(IconName::Plus)
                .off(self.disabled || editing)
                .on_click(self.open(AgentPage::Connect))
        };
        let heading = h_flex()
            .gap(Space::Medium)
            .child(layout::title("Agents", window))
            .children((self.local && compact).then(install))
            .children(connect.then(button));
        v_flex().gap(Space::Large).child(heading).child(tabs)
    }
}
