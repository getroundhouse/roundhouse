//! A token pasted into the panel is handed to the hub and kept nowhere else. Its field is made anew once the hub has
//! answered, so nothing of it stays.

use gpui_kit::{App, Bounds, Context, FocusHandle, Pixels, ScrollHandle, Task, Window};
use protocol::client::accounts::{AccountConnect, AccountDisconnect};
use protocol::model::{Account, AccountId, AgentKind, LoginToken};

use super::super::field::Field;
use super::super::redraw::{RedrawAt, bring_into_sight};
use super::Asking;
use super::words;
use crate::asking::{self, Question};

/// Kept only while the page shows, so a token half pasted goes with it.
#[derive(Default)]
pub(super) struct Kept {
    pub(super) panel: Option<Panel>,
    not_disconnected: Option<(AccountId, String)>,
    /// `None` while there's no hub to ask.
    pub(super) asking: Option<Asking>,
    pub(super) choosing: super::choosing::Choosing,
    pub(super) reserving: Option<super::reserving::Reserving>,
    /// Where focus goes back to as the panel goes while it has it, so keys still reach Settings.
    settings_focus: Option<FocusHandle>,
    redraw: RedrawAt,
}

pub(super) struct Panel {
    pub(super) agent: AgentKind,
    pub(super) to: To,
    pub(super) token: Field,
    pub(super) refused: Option<String>,
    /// It goes with the panel, so an answer to a panel that was closed, or replaced by another, lands on none.
    connecting: Option<Task<()>>,
    reveal: bool,
    pub(super) focus: FocusHandle,
}

impl Panel {
    pub(super) fn is_for(&self, id: &AccountId) -> bool {
        matches!(&self.to, To::Account { id: of, .. } if of == id)
    }
}

pub(super) enum To {
    /// Called what's typed here.
    New { name: Field },
    /// `held` is whether the hub holds its login, rather than it having been disconnected.
    Account { id: AccountId, name: String, held: bool },
}

impl Kept {
    pub(super) fn drawn(
        &mut self,
        asking: Option<Asking>,
        settings_focus: FocusHandle,
        changes_at_ms: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        (self.asking, self.settings_focus) = (asking, Some(settings_focus));
        self.redraw.set(changes_at_ms, cx);
    }

    pub(super) fn can_ask(&self) -> bool {
        self.asking.is_some()
    }

    pub(super) fn not_disconnected(&self, id: &AccountId) -> Option<&str> {
        self.not_disconnected.as_ref().filter(|(of, _)| of == id).map(|(_, said)| said.as_str())
    }

    pub(super) fn open_new(&mut self, agent: AgentKind, window: &mut Window, cx: &mut Context<Self>) {
        let name = Field::new(window, cx, |input| input, Kept::connect);
        self.open(agent, To::New { name }, window, cx);
    }

    pub(super) fn open_for(
        &mut self,
        agent: AgentKind,
        account: &Account,
        called: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = To::Account { id: account.id.clone(), name: called, held: account.held_login.is_some() };
        self.open(agent, to, window, cx);
    }

    fn open(&mut self, agent: AgentKind, to: To, window: &mut Window, cx: &mut Context<Self>) {
        let token = Field::token(window, cx, Kept::connect);
        let focus = cx.focus_handle();
        self.panel = Some(Panel { agent, to, token, refused: None, connecting: None, reveal: true, focus });
        self.not_disconnected = None;
        cx.notify();
    }

    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away_panel(window, cx);
    }

    /// Its fields go too, so focus goes back to Settings, where keys still reach it.
    fn put_away_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.take() else { return };
        if let Some(settings) = &self.settings_focus
            && panel.focus.contains_focused(window, cx)
        {
            window.focus(settings, cx);
        }
        cx.notify();
    }

    pub(super) fn can_connect(&self, cx: &App) -> bool {
        let Some(panel) = &self.panel else { return false };
        let named = match &panel.to {
            To::New { name } => name.filled(cx),
            To::Account { .. } => true,
        };
        self.can_ask() && panel.connecting.is_none() && panel.token.filled(cx) && named
    }

    pub(super) fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect(cx) {
            return;
        }
        let (Some(asking), Some(panel)) = (self.asking.clone(), self.panel.as_mut()) else { return };
        let token = LoginToken::new(panel.token.value(cx));
        let (name, account) = match &panel.to {
            To::New { name } => (name.value(cx), None),
            To::Account { id, name, .. } => (name.clone(), Some(id.clone())),
        };
        let (agent, renewing) = (panel.agent, account.is_some());
        let connecting = asking.hub.ask(AccountConnect { agent, name, token, account });
        panel.connecting = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = connecting.recv().await;
            let _ = this.update_in(cx, |this, window, cx| this.answered(answer, renewing, window, cx));
        }));
        cx.notify();
    }

    /// The token's field is made anew, so what was pasted is gone. The panel is the one that asked, since the wait
    /// goes with it.
    fn answered(
        &mut self,
        answer: client_core::Result<Account>,
        renewing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match answer.map_err(|e| words::refused(&e, renewing)) {
            Ok(_) => self.put_away_panel(window, cx),
            Err(said) => {
                let token = Field::token(window, cx, Kept::connect);
                let Some(panel) = self.panel.as_mut() else { return };
                (panel.token, panel.refused, panel.connecting) = (token, Some(said), None);
                cx.notify();
            }
        }
    }

    pub(super) fn laid_out(&mut self, bounds: Bounds<Pixels>, scroll: &ScrollHandle, window: &mut Window) {
        let Some(panel) = self.panel.as_mut().filter(|panel| panel.reveal) else { return };
        panel.reveal = false;
        if bring_into_sight(scroll, bounds) {
            window.on_next_frame(|window, _| window.refresh());
        }
    }

    pub(super) fn ask_to_disconnect(&mut self, id: AccountId, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.not_disconnected = None;
        let asked = Question {
            id: "disconnect-agent-account",
            title: words::disconnect_asks(name).into(),
            says: words::DISCONNECT_SAYS.into(),
            keep: "Cancel",
            act: "Disconnect",
            removes: true,
        };
        let this = cx.weak_entity();
        asking::ask(asked, window, cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| this.disconnect(id.clone(), cx));
        });
    }

    pub(super) fn disconnect(&mut self, id: AccountId, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else {
            self.not_disconnected = Some((id, words::NO_HUB_TO_DISCONNECT.to_string()));
            cx.notify();
            return;
        };
        let disconnecting = asking.hub.ask(AccountDisconnect { id: id.clone() });
        cx.spawn(async move |this, cx| {
            let answer = disconnecting.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.not_disconnected = answer.err().map(|e| (id, words::disconnect_failed(&e)));
                cx.notify();
            });
        })
        .detach();
    }
}
