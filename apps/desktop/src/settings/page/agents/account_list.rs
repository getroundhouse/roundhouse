use client_core::Agents;
use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Div, Entity, IntoElement, ParentElement as _, RenderOnce, ScrollHandle, Styled as _,
    Window,
};
use protocol::model::{Account, AccountDefault, AgentDescription};

use self::kept::{Kept, To};
use super::super::lists::{heading, list, said_in_the_list};
use super::super::panel::OpenPanel;
use super::super::{Asking, Body, OfHub, Page, PageId, Within, layout};
use super::{kept, panel, reserving, row, words};

pub(in super::super) fn page(hub: &OfHub) -> Page {
    let (records, asking) = (hub.records.clone(), hub.asking.clone());
    let draw = Box::new(move |within: &Within| {
        AgentsPage { records: records.clone(), asking: asking.clone(), within: within.clone() }.into_any_element()
    });
    let body = Body::Own { about: words::ABOUT, draw };
    Page { id: PageId::Agents, name: "Agents".into(), icon: Lucide::Bot, body }
}

#[derive(IntoElement)]
struct AgentsPage {
    pub(super) records: Snapshot,
    pub(super) asking: Option<Asking>,
    pub(super) within: Within,
}

pub(super) struct Drawing<'a> {
    pub(super) records: &'a Snapshot,
    pub(super) kept: &'a Entity<Kept>,
    pub(super) layout: layout::Collection,
    pub(super) agents: &'a Agents,
    /// The page's scroll, to bring a panel into sight as it opens.
    pub(super) scroll: &'a ScrollHandle,
    pub(super) open_panel: &'a OpenPanel,
    /// The one moment every row says a time as of.
    pub(super) now_ms: i64,
    pub(super) defaults: Option<&'a [AccountDefault]>,
}

impl Drawing<'_> {
    /// Whether `account` is the default for its kind. While Automatic chooses for the kind, none is, though the hub
    /// keeps the one chosen before.
    pub(super) fn is_default(&self, account: &Account) -> bool {
        let chosen = |choice: &AccountDefault| !choice.automatic && choice.account == account.id;
        self.defaults.is_some_and(|defaults| defaults.iter().any(chosen))
    }
}

impl RenderOnce for AgentsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state("settings-agents", cx, |_, _| Kept::default());
        let now_ms = look::now_ms(cx);
        let records = &self.records;
        let (found, added) = listed(records);
        let accounts = found.iter().chain(&added).copied();
        let changes_at_ms = row::changes_at_ms(records, accounts, now_ms, look::next_day_at_ms(now_ms, cx));
        let focus = self.within.focus.clone();
        kept.update(cx, |kept, cx| kept.drawn(self.asking, focus, changes_at_ms, cx));
        let defaults = records.hub_settings().and_then(|settings| settings.account_defaults.as_deref());
        let (agents, scroll, open_panel) = (records.agents(), &self.within.scroll, &self.within.open_panel);
        let state = kept.read(cx);
        let editing = state.panel.is_some() || state.reserving.is_some();
        let layout = layout::Collection::new(self.within.width, editing, row::COLUMNS);
        let drawing = Drawing { layout, records, kept: &kept, agents, scroll, open_panel, now_ms, defaults };
        let kinds: Vec<_> = drawing.agents.with_logins().collect();
        let connect = connect_button(&drawing, &kinds, state.can_ask() && state.panel.is_none());
        let header = v_flex()
            .gap(look::Space::Small)
            .child(layout::header("Agents", connect, window))
            .child(super::defaults::section(&drawing, &added, window, cx));
        let editor = editors(&drawing, &added, window, cx);
        let lists = v_flex()
            .gap(look::Space::XXLarge)
            .child(found_list(&drawing, &found, window, cx))
            .child(added_list(&drawing, &added, window, cx));
        layout::page(layout::RECORDS).child(header).child(layout.show(lists, editor, cx))
    }
}

fn editors(drawing: &Drawing<'_>, accounts: &[&Account], window: &Window, cx: &App) -> Option<AnyElement> {
    let state = drawing.kept.read(cx);
    let login = state.panel.as_ref().map(|p| panel::panel(drawing, p, window, cx));
    let reserve = accounts.iter().find_map(|account| reserving::panel(drawing, account, window, cx));
    match (login, reserve) {
        (Some(login), Some(reserve)) => {
            Some(v_flex().gap(look::Space::XXLarge).child(login).child(reserve).into_any_element())
        }
        (login, reserve) => login.or(reserve),
    }
}

/// The accounts found and those added. In Added, the logins the hub holds go before those that were disconnected, since
/// agents can run only under those.
pub(super) fn listed(records: &Snapshot) -> (Vec<&Account>, Vec<&Account>) {
    let (mut added, mut found): (Vec<&Account>, Vec<&Account>) =
        records.accounts().partition(|account| account.login_agent.is_some());
    let called = |account: &Account| crate::names::called(records, account).to_lowercase();
    found.sort_by_cached_key(|account| (called(account), account.id.clone()));
    added.sort_by_cached_key(|account| (account.held_login.is_none(), called(account), account.id.clone()));
    (found, added)
}

fn found_list(drawing: &Drawing<'_>, found: &[&Account], window: &Window, cx: &App) -> Div {
    let rows = found.iter().map(|account| row::row(drawing, account, window, cx));
    let none = found
        .is_empty()
        .then(|| said_in_the_list("accounts-none-found", words::none_found(drawing.agents).into(), window, cx));
    let list = list(cx).children(none).children(rows);
    v_flex().child(heading("Found", None, words::found_says(drawing.agents), None, window, cx)).child(list)
}

fn added_list(drawing: &Drawing<'_>, added: &[&Account], window: &Window, cx: &App) -> Div {
    let said = added.is_empty().then(|| said_in_the_list("accounts-none-added", words::NONE_ADDED.into(), window, cx));
    let rows = added.iter().map(|account| row::row(drawing, account, window, cx));
    let list = list(cx).children(said).children(rows);
    v_flex().child(heading("Added", None, words::ADDED_SAYS, None, window, cx)).child(list)
}

fn connect_button(drawing: &Drawing<'_>, kinds: &[&AgentDescription], on: bool) -> AnyElement {
    let button =
        look::button("accounts-connect", look::ButtonKind::Main, look::ControlSize::Regular, "Connect account")
            .icon(IconName::Plus)
            .off(!on || kinds.is_empty());
    let open = |kept: &Entity<Kept>, agent, sign_in| {
        let kept = kept.clone();
        move |window: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, cx| kept.open(agent, sign_in, To::New, window, cx));
        }
    };
    if let [only] = kinds {
        let open = open(drawing.kept, only.kind, only.sign_in);
        return button.on_click(move |_, window, cx| open(window, cx)).into_any_element();
    }
    let choices: Vec<_> = kinds.iter().map(|agent| (agent.name.clone(), agent.kind, agent.sign_in)).collect();
    let kept = drawing.kept.clone();
    button
        .menu(Anchor::TopRight, move |menu: look::Menu, _, _| {
            choices.iter().fold(menu, |menu, (name, agent, sign_in)| {
                let open = open(&kept, *agent, *sign_in);
                menu.row(look::menu_row(name.clone()).on_choose(move |window, cx| open(window, cx)))
            })
        })
        .into_any_element()
}
