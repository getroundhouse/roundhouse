//! Which account is the default, how each login stands and how a sign-in goes are never kept here, since each frame
//! reads them from the hub's records and settings.

use std::collections::HashSet;

use client_core::records::Snapshot;
use gpui_kit::{Bounds, Context, FocusHandle, Pixels, ScrollHandle, Task, Window};
use protocol::client::github_accounts::{GithubAccountDisconnect, GithubAccountSetDefault, GithubLoginPreview};
use protocol::model::{GithubAccountId, GithubAppId, GithubSignInId};

use super::super::login_timing::Running;
use super::super::panel::Place;
use super::super::redraw::RedrawAt;
use super::app_panel::AppPanel;
use super::gh_choice::ChoosingPanel;
use super::sign_in::SignInPanel;
use super::token::TokenPanel;
use super::{Asking, words};
use crate::asking::{self, Question};

/// Kept only while the page shows, so a token half pasted goes with it.
#[derive(Default)]
pub(super) struct Kept {
    /// `None` while there's no hub to ask.
    pub(super) asking: Option<Asking>,
    /// Where focus goes back to as a panel goes while it has it, so keys still reach Settings.
    settings_focus: Option<FocusHandle>,
    pub(super) panel: Option<Panel>,
    /// Sign-ins put away, so one still waiting isn't shown again while the page shows.
    pub(super) put_away: HashSet<GithubSignInId>,
    pub(super) failed: Option<(Asked, String)>,
    pub(super) choosing: Option<Task<()>>,
    pub(super) running: Running,
    redraw: RedrawAt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    Account(GithubAccountId),
    App(GithubAppId),
}

pub(super) struct Panel {
    pub(super) shows: Shows,
    pub(super) place: Place,
}

pub(super) enum Shows {
    Choosing(ChoosingPanel),
    Token(TokenPanel),
    SignIn(SignInPanel),
    App(AppPanel),
}

impl Panel {
    /// The account whose token is being renewed.
    pub(super) fn renewing(&self) -> Option<&GithubAccountId> {
        match &self.shows {
            Shows::Token(token) => token.renewing.as_ref().map(|renewing| &renewing.id),
            Shows::Choosing(_) | Shows::SignIn(_) | Shows::App(_) => None,
        }
    }
}

impl Kept {
    pub(super) fn drawn(
        &mut self,
        asking: Option<Asking>,
        settings_focus: FocusHandle,
        records: &Snapshot,
        changes_at_ms: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        (self.asking, self.settings_focus) = (asking, Some(settings_focus));
        if let Some(Shows::Choosing(panel)) = self.panel.as_ref().map(|panel| &panel.shows)
            && let Some(gh) = &panel.gh
        {
            gh.refresh_if_needed(cx);
        }
        self.redraw.set(changes_at_ms, cx);
        self.show_waiting(records, cx);
    }

    pub(super) fn can_ask(&self) -> bool {
        self.asking.is_some()
    }

    pub(super) fn failed(&self, at: &Asked) -> Option<&str> {
        self.failed.as_ref().filter(|(asked, _)| asked == at).map(|(_, said)| said.as_str())
    }

    pub(super) fn focus_the_panel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &self.panel {
            panel.place.keep_focus(window, cx);
        }
    }

    pub(super) fn open(&mut self, shows: Shows, cx: &mut Context<Self>) {
        self.panel = Some(Panel { shows, place: Place::opening(cx) });
        self.failed = None;
        cx.notify();
    }

    /// Puts away the sign-in it showed. Its fields go too, so focus goes back to Settings, where keys still reach it.
    pub(super) fn put_away_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.take() else { return };
        if let Shows::SignIn(sign_in) = &panel.shows {
            self.put_away.insert(sign_in.id.clone());
        }
        if let Some(settings) = &self.settings_focus {
            panel.place.give_focus(settings, window, cx);
        }
        cx.notify();
    }

    pub(super) fn laid_out(&mut self, bounds: Bounds<Pixels>, scroll: &ScrollHandle, window: &mut Window) {
        if let Some(panel) = &mut self.panel {
            panel.place.laid_out(bounds, scroll, window);
        }
    }

    /// The hub's settings say which is the default, once it has answered.
    pub(super) fn make_default(
        &mut self,
        account: GithubAccountId,
        apply_to: Vec<protocol::model::WorkspaceId>,
        cx: &mut Context<Self>,
    ) {
        let at = Asked::Account(account.clone());
        let Some(asking) = self.asking.clone() else {
            self.failed = Some((at, words::NO_HUB.to_string()));
            cx.notify();
            return;
        };
        self.failed = None;
        let applying = !apply_to.is_empty();
        if !applying {
            self.running = Running::default();
        }
        let choosing = asking.hub.ask(GithubAccountSetDefault { account: Some(account.clone()), apply_to });
        self.choosing = Some(cx.spawn(async move |this, cx| {
            let answer = choosing.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.choosing = None;
                match answer {
                    Err(e) => {
                        let action = if applying { "switch running workspaces" } else { "make it the default" };
                        this.failed = Some((at, words::couldnt(action, &e)));
                    }
                    Ok(_) if applying => this.running = Running::default(),
                    Ok(_) => {
                        this.running
                            .check(GithubLoginPreview::Account { account }, &asking.hub, cx, |p| &mut p.running);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn ask_to_disconnect(
        &mut self,
        id: GithubAccountId,
        name: &str,
        says: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        let asked = Question {
            id: "disconnect-github-account",
            title: words::disconnect_asks(name).into(),
            says: says.into(),
            keep: "Cancel",
            act: "Disconnect",
            removes: true,
        };
        let this = cx.weak_entity();
        asking::ask(asked, window, cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| this.disconnect(id.clone(), cx));
        });
    }

    pub(super) fn disconnect(&mut self, id: GithubAccountId, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else {
            self.failed = Some((Asked::Account(id), words::NO_HUB.to_string()));
            cx.notify();
            return;
        };
        let disconnecting = asking.hub.ask(GithubAccountDisconnect { id: id.clone() });
        cx.spawn(async move |this, cx| {
            let answer = disconnecting.recv().await;
            let _ = this.update(cx, |this, cx| {
                // An account that's gone was disconnected already, as by another app, which is what was asked.
                if let Err(e) = answer
                    && !e.is_not_found()
                {
                    this.failed = Some((Asked::Account(id), words::couldnt("disconnect it", &e)));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
