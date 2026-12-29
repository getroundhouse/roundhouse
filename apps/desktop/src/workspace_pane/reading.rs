use client_core::marking::{self, Mark};
use gpui_kit::Context;
use protocol::model::{Session, SessionId};

use super::composer::Hub;
use super::{PaneEvent, Showing, WorkspacePane};

/// What's drawn in front is read while there's a hub to mark it read on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OnScreen {
    /// Another workspace's pane is drawn, or Settings or Home is, or what there is to say about the hub.
    #[default]
    No,
    /// It's drawn in a window another app is in front of.
    Behind,
    InFront,
}

#[derive(Default)]
pub(super) struct Reading {
    on_screen: OnScreen,
    read: marking::Reading,
}

impl WorkspacePane {
    /// A chat that comes to be read is, and the files are listed again if a turn ended while it wasn't.
    pub(crate) fn set_on_screen(&mut self, on_screen: OnScreen, cx: &mut Context<Self>) {
        if self.reading.on_screen != on_screen {
            self.reading.on_screen = on_screen;
            self.finish_if_hidden(cx);
            self.showing_changed(cx);
            if self.being_read() {
                self.catch_up_files(cx);
            }
        }
    }

    pub(super) fn drawn(&self) -> bool {
        self.reading.on_screen != OnScreen::No
    }

    pub(super) fn being_read(&self) -> bool {
        self.reading.on_screen == OnScreen::InFront && self.hub == Hub::Here
    }

    /// The chat showing while the pane is being read, and not while the file tab covers it.
    pub(crate) fn chat_being_read(&self) -> Option<&SessionId> {
        self.active.as_ref().filter(|_| self.being_read() && self.showing() == Showing::Chat)
    }

    /// Brings what follows the chat showing up to date, after anything that changes which chat is showing, or what it
    /// holds, or whether it's drawn or read.
    pub(super) fn showing_changed(&mut self, cx: &mut Context<Self>) {
        if !self.drawn() || self.showing() != Showing::Chat {
            self.model_picker = None;
        }
        self.leave_dropped_unless_in_front();
        self.file_tab_follows(cx);
        self.dictation_follows_its_composer(cx);
        self.read_showing(cx);
        self.transcripts_shown(cx);
        self.terminals_shown(cx);
    }

    fn read_showing(&mut self, cx: &mut Context<Self>) {
        // Without a hub, nothing is read. A chat that isn't in front any more, because another app or chat is, is
        // forgotten, so coming back reads it again once the hub is back.
        if self.hub == Hub::Away {
            let in_front = self
                .active
                .as_ref()
                .filter(|_| self.reading.on_screen == OnScreen::InFront && self.showing() == Showing::Chat);
            if self.drawn() {
                self.reading.read.forget_unless(in_front);
            }
            return;
        }
        let showing = self.session().filter(|_| self.being_read() && self.showing() == Showing::Chat).cloned();
        if self.reading.read.read(showing.as_ref())
            && let Some(session) = showing
        {
            self.held(&session.id).marking = Some(session.reply_seq);
            self.mark(&session, Mark::Read, cx);
        }
    }

    pub fn shows_unread(&self, session: &Session) -> bool {
        session.unread()
            && self.chats.get(&session.id).and_then(|chat| chat.marking).is_none_or(|reply| reply < session.reply_seq)
    }

    pub(crate) fn mark(&mut self, session: &Session, mark: Mark, cx: &mut Context<Self>) {
        let (id, reply) = (session.id.clone(), session.reply_seq);
        let marking = mark.chat(&self.linked, session);
        cx.spawn(async move |this, cx| {
            let marked = marking.recv().await;
            let _ = this.update(cx, |t, cx| {
                if let Some(chat) = t.chats.get_mut(&id)
                    && chat.marking == Some(reply)
                {
                    chat.marking = None;
                }
                if let Err(e) = marked {
                    cx.emit(PaneEvent::Error(mark.couldnt_mark_the_chat(&e)));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
