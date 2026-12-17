//! The window keeps how a sign-in stands, in `crate::tool_sign_in`, so it goes on while the page doesn't show. One that
//! came to nothing is the dialog it was started from again, with what was typed in it and why.

use gpui_kit::{App, Context, Window};
use protocol::model::ToolServer;

use super::kept::Kept;
use super::words;
use crate::tool_sign_in::{SignInTo, Stands, ToolSigningIn, UnderWay};

impl Kept {
    pub(super) fn sign_in(&mut self, to: SignInTo, window: &mut Window, cx: &mut Context<Self>) {
        if self.signing_in.update(cx, |signing_in, cx| signing_in.start(to, cx)) {
            self.close_form(window, cx);
        }
    }

    pub(super) fn sign_in_again(&mut self, server: &ToolServer, window: &mut Window, cx: &mut Context<Self>) {
        self.sign_in(SignInTo::again(server), window, cx);
    }

    pub(super) fn put_away_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.signing_in_here(cx).and_then(|under| {
            let draft = under.oauth.as_ref()?;
            (!matches!(under.to(), SignInTo::Again { .. })).then(|| (under.to().clone(), draft.clone()))
        });
        self.signing_in.update(cx, ToolSigningIn::put_away);
        if let Some((to, draft)) = restore {
            self.open_sign_in_refused(to, "Sign-in cancelled.".into(), window, cx);
            self.show_review(draft, None);
        }
    }

    pub(super) fn open_sign_in_page(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.signing_in.update(cx, |signing_in, cx| signing_in.open_page(cx));
    }

    pub(super) fn try_sign_in_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.signing_in.read(cx).under_way().map(|under_way| under_way.to().clone()) {
            self.sign_in(to, window, cx);
        }
    }

    pub(super) fn signing_in_here<'a>(&self, cx: &'a App) -> Option<&'a UnderWay> {
        let underway = self.signing_in.read(cx).under_way()?;
        (underway.project(&self.records)?.id == self.project.id).then_some(underway)
    }

    pub(super) fn follow_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((to, why)) = self.signing_in_here(cx).and_then(came_to_nothing) {
            let draft = self.signing_in_here(cx).and_then(|under| under.oauth.clone());
            self.open_sign_in_refused(to, why.clone(), window, cx);
            if let Some(draft) = draft {
                self.show_review(draft, Some(why));
            }
            self.signing_in.update(cx, ToolSigningIn::put_away);
        }
        cx.notify();
    }
}

/// `None` while it hasn't, and for one to sign in to again, which has its own dialog say so.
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
