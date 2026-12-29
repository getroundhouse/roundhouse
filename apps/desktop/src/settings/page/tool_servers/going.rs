//! Nothing in the dialog changes what was sent while the hub saves it, and Cancel, or the dialog going, lets go of the
//! save.

use client_core::ToolServerSaving;
use client_core::tool_server_checks::Saved;
use client_core::tool_server_edits::Does;
use gpui_kit::{App, Context, Task, Window};
use protocol::client::tool_server_saves::SaveWhen;
use protocol::model::ToolSignInId;

use super::kept::Kept;
use super::words;

/// A wait in it goes with the dialog, so an answer to a dialog that was closed, or replaced by another, lands on none.
pub(super) enum FormStands {
    /// It's open, to be filled in and sent.
    Open,
    /// Until the browser opens, only this form owns the attempt.
    Starting(ToolSignInId),
    /// Being saved, which ends once the hub has asked the server for its tools where it asks.
    Saving { when: SaveWhen, _saving: ToolServerSaving, _wait: Task<()> },
    /// It was refused, with why, for the person to read.
    Refused(String),
    /// They choose whether to go on anyway.
    NotListed(String),
}

impl FormStands {
    pub(super) fn is_waiting(&self) -> bool {
        match self {
            FormStands::Starting(_) | FormStands::Saving { .. } => true,
            FormStands::Open | FormStands::Refused(_) | FormStands::NotListed(_) => false,
        }
    }

    pub(super) fn why_not(&self) -> Option<&str> {
        match self {
            FormStands::Refused(why) | FormStands::NotListed(why) => Some(why),
            FormStands::Open | FormStands::Starting(_) | FormStands::Saving { .. } => None,
        }
    }

    /// It may be for the way there was.
    pub(super) fn way_chosen(&mut self) {
        match self {
            FormStands::Refused(_) | FormStands::NotListed(_) => *self = FormStands::Open,
            FormStands::Open | FormStands::Starting(_) | FormStands::Saving { .. } => {}
        }
    }

    /// Opens the form again after a server didn't list its tools, so it's asked again.
    pub(super) fn field_changed(&mut self) {
        match self {
            FormStands::NotListed(_) => *self = FormStands::Open,
            FormStands::Open | FormStands::Starting(_) | FormStands::Saving { .. } | FormStands::Refused(_) => {}
        }
    }

    /// The hub doesn't say when it has done, so it's for as long as the save is under way.
    pub(super) fn asks(&self, is_asked: impl FnOnce() -> bool) -> bool {
        match self {
            FormStands::Saving { when, .. } => *when == SaveWhen::Listed && is_asked(),
            FormStands::Starting(_) | FormStands::Open | FormStands::Refused(_) | FormStands::NotListed(_) => false,
        }
    }
}

impl Kept {
    pub(super) fn can_go(&self, cx: &App) -> bool {
        let Some(form) = self.form.as_ref() else { return false };
        self.can_ask()
            && self.oauth.checking.is_none()
            && !form.stands.is_waiting()
            && form.filled(cx)
            && self.conflict(form, cx).is_none()
            && (form.does(cx) != Does::SignIn || self.signing_in.read(cx).blocking(&self.project.id).is_none())
    }

    /// It's what Try again does too.
    pub(super) fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_go(cx) {
            return;
        }
        let Some(form) = self.form.as_ref() else { return };
        match form.does(cx) {
            Does::SignIn if self.has_oauth() => self.inspect(true, cx),
            Does::SignIn => self.launch(None, cx),
            Does::Add | Does::Save => self.save(SaveWhen::Listed, window, cx),
        }
    }

    pub(super) fn go_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_go(cx) {
            return;
        }
        self.save(SaveWhen::Anyway, window, cx);
    }

    fn save(&mut self, when: SaveWhen, window: &mut Window, cx: &mut Context<Self>) {
        let Some((hub, form)) = self.asking.clone().zip(self.form.as_ref()) else {
            return self.stand(FormStands::Open, cx);
        };
        // A server that's signed in to is added once that's approved.
        let Some(of) = form.to_save(&self.project.id, cx) else { return };
        let (name, url) = (form.name.value(cx), form.url.value(cx));
        let (saving, answer) = ToolServerSaving::start(&hub.hub, of, when, name, url);
        let wait = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.recv().await;
            let _ = this.update_in(cx, |this, window, cx| this.answered(answer, window, cx));
        });
        self.stand(FormStands::Saving { when, _saving: saving, _wait: wait }, cx);
    }

    /// The dialog is the one that asked, since the wait goes with it.
    fn answered(&mut self, answer: client_core::Result<Saved>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_ref() else { return };
        let does = form.does(cx);
        match answer {
            Ok(Saved::Saved(_)) => self.close_form(window, cx),
            Ok(Saved::NotListed(why)) => self.stand(FormStands::NotListed(why), cx),
            Ok(Saved::LetGo) => self.stand(FormStands::Open, cx),
            Err(e) => self.stand(FormStands::Refused(words::couldnt(words::to_do(does), &e)), cx),
        }
    }

    fn stand(&mut self, stands: FormStands, cx: &mut Context<Self>) {
        if let Some(form) = self.form.as_mut() {
            form.stands = stands;
        }
        cx.notify();
    }
}
