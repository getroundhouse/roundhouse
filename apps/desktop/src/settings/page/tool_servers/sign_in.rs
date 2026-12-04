//! The window keeps how a sign-in stands, in `crate::tool_sign_in`, so it goes on while the page doesn't show. One that
//! came to nothing is the panel it was started from again, with what was typed in it and why.

use gpui_kit::{Context, Window};
use protocol::model::ToolServer;

use super::kept::{Kept, Shows};
use super::words;
use crate::tool_sign_in::{SignInTo, Stands, ToolSigningIn, UnderWay};

impl Kept {
    pub(super) fn sign_in(&mut self, to: SignInTo, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away_panel(window, cx);
        self.signing_in.update(cx, |signing_in, cx| signing_in.start(to, cx));
    }

    pub(super) fn sign_in_again(&mut self, server: &ToolServer, window: &mut Window, cx: &mut Context<Self>) {
        self.sign_in(SignInTo::again(server), window, cx);
    }

    pub(super) fn put_away_sign_in(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.signing_in.update(cx, ToolSigningIn::put_away);
    }

    pub(super) fn open_sign_in_page(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.signing_in.update(cx, |signing_in, cx| signing_in.open_page(cx));
    }

    pub(super) fn try_sign_in_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.signing_in.read(cx).under_way().map(|under_way| under_way.to().clone()) {
            self.sign_in(to, window, cx);
        }
    }

    pub(super) fn follow_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = matches!(self.panel.as_ref().map(|panel| &panel.shows), Some(Shows::SigningIn));
        let signing_in = self.signing_in.read(cx);
        let Some(under_way) = signing_in.under_way() else {
            if shown {
                self.put_away_panel(window, cx);
            }
            return;
        };
        if let Some((to, why)) = came_to_nothing(under_way) {
            self.put_away_panel(window, cx);
            self.open_sign_in_refused(to, why, window, cx);
            self.put_away_sign_in(window, cx);
        } else if shown {
            // What had it may not be drawn as it stands now.
            self.focus_the_panel(window, cx);
        } else {
            self.put_away_panel(window, cx);
            self.open(Shows::SigningIn, cx);
        }
        cx.notify();
    }
}

/// `None` while it hasn't, and for one to sign in to again, which has its own panel say so.
fn came_to_nothing(under_way: &UnderWay) -> Option<(SignInTo, String)> {
    let to_do = match under_way.to() {
        SignInTo::New(_) => "add",
        SignInTo::Edited(_) => "save",
        SignInTo::Again { .. } => return None,
    };
    let why = match under_way.stands() {
        Stands::Starting(_) | Stands::Waiting(_) | Stands::Finishing(_) => return None,
        Stands::NoWay(no_page) => words::another_way(no_page, to_do),
        Stands::Failed(why) => why.clone(),
    };
    Some((under_way.to().clone(), why))
}
