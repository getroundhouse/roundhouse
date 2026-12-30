use client_core::marking::{self, Alerts, Mark};
use gpui_kit::Context;
use protocol::client::chat_lists::ChatRow;
use protocol::model::{ChatId, Seq};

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
            let reappeared = !self.drawn();
            self.reading.on_screen = on_screen;
            if reappeared && self.hub == Hub::Here {
                self.shown(cx);
            }
            self.finish_if_hidden(cx);
            self.showing_changed(cx);
            if self.being_read() {
                self.catch_up_files(cx);
            }
        }
    }

    pub(crate) fn drawn(&self) -> bool {
        self.reading.on_screen != OnScreen::No
    }

    pub(super) fn being_read(&self) -> bool {
        self.reading.on_screen == OnScreen::InFront && self.hub == Hub::Here
    }

    /// The chat showing while the pane is being read, and not while the file tab covers it.
    pub(crate) fn chat_being_read(&self) -> Option<&ChatId> {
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
        self.sync_chat_reads(cx);
        self.read_showing(cx);
        self.transcripts_shown(cx);
        self.terminals_shown(cx);
    }

    fn read_showing(&mut self, cx: &mut Context<Self>) {
        // The link can come back before the selected chat. Keep the same reply marked unread
        // while its metadata reloads, unless the person has gone elsewhere.
        if self.hub == Hub::Away || (self.drawn() && self.reads.open.is_none()) {
            let in_front = self
                .active
                .as_ref()
                .filter(|_| self.reading.on_screen == OnScreen::InFront && self.showing() == Showing::Chat);
            if self.drawn() {
                self.reading.read.forget_unless(in_front);
            }
            return;
        }
        let showing = self
            .reads
            .open
            .as_ref()
            .map(|chat| chat.meta.as_ref())
            .filter(|_| self.being_read() && self.showing() == Showing::Chat);
        if self.reading.read.read(showing)
            && let Some(chat) = showing
        {
            let (id, reply) = (chat.id.clone(), chat.reading.reply_seq);
            let marking = Mark::Read.open_chat(&self.linked, chat);
            self.held(&id).marking = Some(reply);
            Self::marked(id, reply, Mark::Read, marking, cx);
        }
    }

    pub fn shows_unread(&self, chat: &ChatRow) -> bool {
        self.chat_alerts(chat).unread > 0
    }

    pub(super) fn chat_alerts(&self, chat: &ChatRow) -> Alerts {
        let alerts = Alerts::chat(chat);
        let marking = self.chats.get(&chat.id).and_then(|chat| chat.marking);
        if marking.is_some_and(|reply| reply >= chat.reply_seq) { alerts.after_read() } else { alerts }
    }

    pub(crate) fn mark(&mut self, chat: &ChatRow, mark: Mark, cx: &mut Context<Self>) {
        let (id, reply) = (chat.id.clone(), chat.reply_seq);
        Self::marked(id, reply, mark, mark.chat(&self.linked, chat), cx);
    }

    fn marked(id: ChatId, reply: Seq, mark: Mark, marking: client_core::Reply<()>, cx: &mut Context<Self>) {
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
