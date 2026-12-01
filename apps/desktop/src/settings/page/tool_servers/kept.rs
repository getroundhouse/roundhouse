//! What a server is called, where it is and how it knows the person are never kept here, since each frame reads them
//! from the hub's records.

use gpui_kit::{App, Bounds, Context, Entity, FocusHandle, Pixels, ScrollHandle, Window};
use protocol::client::tool_servers::ToolServerRemove;
use protocol::model::{ToolServer, ToolServerId};

use super::super::panel::Place;
use super::Asking;
use super::form::{Form, Of};
use super::words;
use crate::asking::{self, Question};
use crate::tool_sign_in::{EditedServer, SignInTo, ToolSigningIn, UnderWay};

/// Kept only while the page shows, so a key half pasted goes with it.
pub(super) struct Kept {
    pub(super) signing_in: Entity<ToolSigningIn>,
    /// `None` while there's no hub to ask.
    pub(super) asking: Option<Asking>,
    /// Where focus goes back to as a panel goes while it has it, so keys still reach Settings.
    settings_focus: Option<FocusHandle>,
    pub(super) panel: Option<Panel>,
    failed: Option<(ToolServerId, String)>,
}

pub(super) struct Panel {
    pub(super) shows: Shows,
    pub(super) place: Place,
}

pub(super) enum Shows {
    Form(Box<Form>),
    SigningIn,
}

impl Kept {
    pub(super) fn new(signing_in: Entity<ToolSigningIn>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&signing_in, window, |kept, _, window, cx| kept.follow_sign_in(window, cx)).detach();
        // One may have been started, or ended, before the page showed. This is while the window draws, so it's shown
        // once that's done.
        cx.defer_in(window, Self::follow_sign_in);
        Self { signing_in, asking: None, settings_focus: None, panel: None, failed: None }
    }

    pub(super) fn drawn(&mut self, asking: Option<Asking>, settings_focus: FocusHandle) {
        (self.asking, self.settings_focus) = (asking, Some(settings_focus));
    }

    pub(super) fn can_ask(&self) -> bool {
        self.asking.is_some()
    }

    pub(super) fn failed(&self, id: &ToolServerId) -> Option<&str> {
        self.failed.as_ref().filter(|(server, _)| server == id).map(|(_, said)| said.as_str())
    }

    /// The one it edits, by a sign-in too. `None` for a panel under Added's heading.
    pub(super) fn panel_under<'a>(&'a self, cx: &'a App) -> Option<&'a ToolServerId> {
        match &self.panel.as_ref()?.shows {
            Shows::Form(form) => match &form.of {
                Of::Had(was) => Some(&was.id),
                Of::New(_) => None,
            },
            Shows::SigningIn => match self.signing_in.read(cx).under_way().map(UnderWay::to)? {
                SignInTo::Edited(EditedServer { was, .. }) => Some(&was.id),
                SignInTo::New(_) | SignInTo::Again { .. } => None,
            },
        }
    }

    pub(super) fn open(&mut self, shows: Shows, cx: &mut Context<Self>) {
        self.panel = Some(Panel { shows, place: Place::opening(cx) });
        self.failed = None;
        cx.notify();
    }

    /// Focus something in it had goes back to Settings, where keys still reach it.
    pub(super) fn put_away_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.take() else { return };
        if let Some(settings) = &self.settings_focus {
            panel.place.give_focus(settings, window, cx);
        }
        cx.notify();
    }

    pub(super) fn focus_the_panel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &self.panel {
            panel.place.keep_focus(window, cx);
        }
    }

    pub(super) fn laid_out(&mut self, bounds: Bounds<Pixels>, scroll: &ScrollHandle, window: &mut Window) {
        if let Some(panel) = &mut self.panel {
            panel.place.laid_out(bounds, scroll, window);
        }
    }

    pub(super) fn ask_to_remove(&mut self, server: &ToolServer, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let asked = Question {
            id: "remove-mcp-server",
            title: words::remove_asks(&server.name).into(),
            says: words::remove_says(&server.auth).into(),
            keep: "Cancel",
            act: "Remove",
            removes: true,
        };
        let (id, this) = (server.id.clone(), cx.weak_entity());
        asking::ask(asked, window, cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| this.remove(id.clone(), cx));
        });
    }

    fn remove(&mut self, id: ToolServerId, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else {
            self.failed = Some((id, words::NO_HUB.to_string()));
            cx.notify();
            return;
        };
        let asked = id.clone();
        let answer = asking.hub.ask(ToolServerRemove { id: asked });
        cx.spawn(async move |this, cx| {
            // One that's gone already is as good as removed.
            let answer = answer.recv().await.map(drop).or_else(|e| if e.is_not_found() { Ok(()) } else { Err(e) });
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = answer {
                    this.failed = Some((id, words::couldnt("remove it", &e)));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
