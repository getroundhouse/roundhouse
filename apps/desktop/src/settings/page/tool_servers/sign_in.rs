//! The form owns the initial check. Once the browser opens, the window keeps the draft in its project's row.

use client_core::mcp_oauth::Draft;
use client_ui::mcp_sign_in::Action;
use gpui_kit::{App, Context, Window};
use protocol::model::{ToolServer, ToolSignInId};

use super::going::FormStands;
use super::kept::Kept;
use super::words;
use crate::tool_sign_in::{SignInTo, Stands, UnderWay};

impl Kept {
    pub(super) fn checking(&self) -> bool {
        self.oauth.checking.is_some() || self.launching().is_some()
    }

    fn launching(&self) -> Option<&ToolSignInId> {
        let FormStands::Starting(id) = &self.form.as_ref()?.stands else { return None };
        Some(id)
    }

    pub(super) fn rows<'a>(&self, cx: &'a App) -> impl Iterator<Item = &'a UnderWay> {
        self.signing_in.read(cx).in_project(&self.project.id).filter(|u| Some(u.id()) != self.launching())
    }

    pub(super) fn launch(&mut self, draft: Option<Draft>, cx: &mut Context<Self>) {
        let Some(form) = &mut self.form else { return };
        let to = form.signs_in_to(&self.project.id, cx);
        if let Some(id) = self.signing_in.update(cx, |s, cx| s.start_with(&self.project.id, to, draft, cx)) {
            form.stands = FormStands::Starting(id);
            cx.notify();
        }
    }

    pub(super) fn sign_in_again(&mut self, server: &ToolServer, _: &mut Window, cx: &mut Context<Self>) {
        self.signing_in.update(cx, |s, cx| s.start(&self.project.id, SignInTo::again(server), cx));
    }

    pub(super) fn cancel_form(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.launching().cloned() {
            self.discard(&id, cx);
        }
        self.form = None;
        self.oauth.reset();
        cx.notify();
    }

    pub(super) fn follow_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(id) = self.launching().cloned() else { return };
        let Some(under) = self.signing_in.read(cx).in_project(&self.project.id).find(|u| u.id() == &id) else {
            return self.close_form(window, cx);
        };
        let why = match under.stands() {
            Stands::Starting(_) => return,
            Stands::Waiting(_) | Stands::Finishing(_) | Stands::TimedOut => return self.close_form(window, cx),
            Stands::NoWay(no_page) => {
                let verb = if matches!(under.to(), SignInTo::New(_)) { "add" } else { "save" };
                words::another_way(no_page, verb)
            }
            Stands::Review(why) | Stands::Permissions(why) | Stands::Failed(why) => why.clone(),
        };
        if let Some(draft) =
            under.setup().filter(|_| self.oauth.showing() || matches!(under.stands(), Stands::Review(_)))
        {
            self.show_review(draft.clone(), Some(why));
        } else if let Some(form) = &mut self.form {
            if under.setup().is_none() {
                self.oauth.reset();
            }
            form.stands = FormStands::Refused(why);
        }
        self.discard(&id, cx);
    }

    pub(super) fn discard(&mut self, id: &ToolSignInId, cx: &mut Context<Self>) {
        self.signing_in.update(cx, |s, cx| s.put_away(id, cx));
    }

    pub(super) fn back_to_setup(&mut self, id: &ToolSignInId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.rows(cx).find(|u| u.id() == id) else { return };
        let to = under.to().clone();
        let draft = under.setup().cloned();
        self.discard(id, cx);
        self.reopen_form(to, window, cx);
        if let Some(draft) = draft {
            self.show_review(draft, None);
        }
    }

    pub(super) fn recover(&mut self, id: &ToolSignInId, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_ask() || self.signing_in.read(cx).blocking(&self.project.id).is_some() {
            return;
        }
        let Some(under) = self.rows(cx).find(|u| u.id() == id) else { return };
        if let SignInTo::Again { id: server, .. } = under.to() {
            let Some(server) = self.records.tool_server(server).cloned() else { return };
            if matches!(action, Action::Retry) {
                return self.sign_in_again(&server, window, cx);
            }
            self.discard(id, cx);
            self.open_edit(&server, window, cx);
        } else if matches!(action, Action::Retry) {
            let to = under.to().clone();
            let draft = under.setup().cloned();
            self.signing_in.update(cx, |s, cx| {
                s.put_away(id, cx);
                s.start_with(&self.project.id, to, draft, cx);
            });
            return;
        } else {
            self.back_to_setup(id, window, cx);
        }
        match action {
            Action::Permissions => self.oauth_action(client_ui::mcp_oauth::Action::Permissions, window, cx),
            Action::Review if !self.oauth.showing() => self.inspect(false, cx),
            _ => {}
        }
    }
}
