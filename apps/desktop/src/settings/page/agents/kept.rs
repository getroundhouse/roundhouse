//! A token pasted into the panel is handed to the hub and kept nowhere else. Its field is made anew once the hub has
//! answered, so nothing of it stays.

use client_ui::CommandHandle;
use gpui_kit::{App, Bounds, Context, FocusHandle, Pixels, ScrollHandle, Task, Window};
use protocol::client::accounts::{AccountConnect, AccountDisconnect};
use protocol::model::{Account, AccountId, AgentKind, AgentSignIn, LoginToken};

use super::super::field::Field;
use super::super::redraw::{RedrawAt, bring_into_sight};
use super::super::screens::{AgentPage, Login};
use super::signing_in::SignIn;
use super::{Asking, words};
use crate::asking::{self, Question};

/// Kept only while the page shows, so a token half pasted goes with it.
pub(super) struct Kept {
    pub(super) agent: Option<AgentKind>,
    pub(super) page: AgentPage,
    pub(super) panel: Option<Panel>,
    not_disconnected: Option<(AccountId, String)>,
    /// `None` while there's no hub to ask.
    pub(super) asking: Option<Asking>,
    pub(super) choosing: CommandHandle,
    pub(super) reserving: Option<super::reserving::Reserving>,
    /// Where focus goes back to as the panel goes while it has it, so keys still reach Settings.
    settings_focus: Option<FocusHandle>,
    redraw: RedrawAt,
}

pub(super) struct Panel {
    pub(super) agent: AgentKind,
    pub(super) to: To,
    pub(super) form: Form,
    pub(super) refused: Option<String>,
    reveal: bool,
    pub(super) focus: FocusHandle,
}

pub(super) enum Form {
    Paste { token: Field, name: Option<Field>, connecting: Option<Task<()>> },
    ChatGpt(SignIn),
}

pub(super) enum To {
    New,
    Account { id: AccountId, name: String },
}

impl Kept {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            agent: None,
            page: AgentPage::default(),
            panel: None,
            not_disconnected: None,
            asking: None,
            choosing: CommandHandle::new(cx),
            reserving: None,
            settings_focus: None,
            redraw: RedrawAt::default(),
        }
    }

    pub(super) fn drawn(
        &mut self,
        asking: Option<Asking>,
        settings_focus: FocusHandle,
        changes_at_ms: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        (self.asking, self.settings_focus) = (asking, Some(settings_focus));
        self.redraw.set(changes_at_ms, cx);
        self.finish_sign_in(cx);
    }

    pub(super) fn can_ask(&self) -> bool {
        self.asking.is_some()
    }

    pub(super) fn not_disconnected(&self, id: &AccountId) -> Option<&str> {
        self.not_disconnected.as_ref().filter(|(of, _)| of == id).map(|(_, said)| said.as_str())
    }

    pub(super) fn open(
        &mut self,
        agent: AgentKind,
        sign_in: Option<AgentSignIn>,
        to: To,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = match sign_in {
            Some(AgentSignIn::ChatGpt) => Form::ChatGpt(SignIn::default()),
            Some(AgentSignIn::Unknown) => return,
            None => {
                let name = matches!(to, To::New).then(|| Field::new(window, cx, |input| input, Kept::connect));
                Form::Paste { name, token: Field::token(window, cx, Kept::connect), connecting: None }
            }
        };
        let focus = cx.focus_handle();
        self.panel = Some(Panel { agent, to, form, refused: None, reveal: true, focus });
        self.not_disconnected = None;
        cx.notify();
    }

    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == AgentPage::Connect {
            self.page = AgentPage::List;
        }
        self.put_away_panel(window, cx);
        self.close_reserving(cx);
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
        let Form::Paste { name, token, connecting } = &panel.form else { return false };
        self.can_ask() && connecting.is_none() && token.filled(cx) && name.as_ref().is_none_or(|name| name.filled(cx))
    }

    pub(super) fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect(cx) {
            return;
        }
        let (Some(asking), Some(panel)) = (self.asking.clone(), self.panel.as_mut()) else { return };
        let Form::Paste { name, token, connecting: task } = &mut panel.form else { return };
        let token = LoginToken::new(token.value(cx));
        let (name, account) = match &panel.to {
            To::New => (name.as_ref().map_or_default(|name| name.value(cx)), None),
            To::Account { id, name, .. } => (name.clone(), Some(id.clone())),
        };
        let (agent, renewing) = (panel.agent, account.is_some());
        let connecting = asking.hub.ask(AccountConnect { agent, name, token, account });
        *task = Some(cx.spawn_in(window, async move |this, cx| {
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
            Ok(account) => {
                self.page = AgentPage::Login(Login::Hub(account.id));
                self.put_away_panel(window, cx);
            }
            Err(said) => {
                let token = Field::token(window, cx, Kept::connect);
                let Some(panel) = self.panel.as_mut() else { return };
                if let Form::Paste { token: field, connecting, .. } = &mut panel.form {
                    (*field, panel.refused, *connecting) = (token, Some(said), None);
                }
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

    pub(super) fn ask_to_disconnect(
        &mut self,
        id: AccountId,
        name: &str,
        sign_in: Option<AgentSignIn>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.not_disconnected = None;
        let asked = Question {
            id: "disconnect-agent-account",
            title: words::disconnect_asks(name).into(),
            says: if sign_in == Some(AgentSignIn::ChatGpt) {
                words::DISCONNECT_PLAN.into()
            } else {
                words::DISCONNECT_SAYS.into()
            },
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
