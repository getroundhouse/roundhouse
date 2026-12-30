use std::rc::Rc;
use std::sync::Arc;

use client_core::SelectedChat;
use client_core::chat_selection::closed_between;
use client_core::refusals::couldnt_call;
use client_ui::{EditorReads, FollowedModels, SubscriptionHandle, follow_list};
use gpui_kit::{Context, Task};
use protocol::client::account_limits::{AccountLimitsClient, Heard};
use protocol::client::chat_controls::ChatControlState;
use protocol::client::chat_lists::{ChatList, ChatRow};
use protocol::model::ChatId;

use super::{PaneEvent, WorkspacePane};

pub(super) struct Link {
    pub(super) proposal: Option<client_ui::LinkedProposal>,
}

#[derive(Default)]
pub(super) struct Reads {
    pub(super) list: Option<Arc<ChatList>>,
    pub(super) open: Option<Arc<SelectedChat>>,
    pub(super) link: Option<Link>,
    /// The closing the hub was asked to undo, which can still show after it says it has.
    pub(super) reopening: Option<(ChatId, Option<i64>)>,

    pub(super) queue: Option<super::queue::Following>,
    pub(super) draft_ready: bool,
    pub(super) tabs: Option<Tabs>,
    pub(super) selected: Option<Rc<EditorReads>>,
    pub(super) decision: Option<(client_core::ListWatch<protocol::client::chat_drafts::KeptDecision>, Task<()>)>,
}

pub(super) struct Tabs {
    pub(super) models: FollowedModels,
    pub(super) limits: SubscriptionHandle<Heard>,
    _chats: Task<()>,
}

impl Reads {
    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
        self.clear_editor();
        self.link = None;
    }

    fn clear_editor(&mut self) {
        self.queue = None;
        self.draft_ready = false;
        self.decision = None;
        self.open = None;
    }
}

impl WorkspacePane {
    pub fn chats(&self) -> &[ChatRow] {
        self.reads.list.as_ref().map_or(&[], |list| &list.chats)
    }

    pub(super) fn open_chats(&self) -> impl Iterator<Item = &ChatRow> {
        self.chats().iter().filter(|s| s.is_open())
    }

    pub(super) fn row(&self, id: &ChatId) -> Option<&ChatRow> {
        self.chats().iter().find(|row| &row.id == id)
    }

    /// A chat can be open here before its tab arrives.
    pub(super) fn chat_label(&self, id: &ChatId) -> Option<String> {
        let open = || self.chat().filter(|chat| chat.id == *id).map(SelectedChat::label);
        self.row(id).map(ChatRow::label).or_else(open).map(str::to_owned)
    }

    pub(super) fn controls(&self) -> Option<&ChatControlState> {
        self.chat().map(|chat| chat.controls.as_ref())
    }

    pub fn chat(&self) -> Option<&SelectedChat> {
        self.reads.open.as_deref()
    }

    pub(crate) fn needs_chat_reads(&self) -> bool {
        self.drawn() || self.start.is_some() || self.talking.is_some()
    }

    pub(super) fn sync_chat_reads(&mut self, cx: &mut Context<Self>) {
        if !self.needs_chat_reads() {
            self.shown.release_directory();
            self.cache_clock = None;
            self.reads.tabs = None;
            self.reads.selected = None;
            self.reads.clear_editor();
            return;
        }
        if self.reads.tabs.is_none() {
            self.follow_chats(cx);
        }
        if self.reads.selected.is_none()
            && let Some(id) = self.active.clone()
        {
            let workspace = &self.workspace().id;
            self.reads.selected = Some(EditorReads::follow(&self.linked, workspace, &id, cx, Self::chat_changed));
        }
        self.sync_queue(cx);
    }

    fn follow_chats(&mut self, cx: &mut Context<Self>) {
        let chats = self.linked.chat_list(&self.workspace().id);
        self.reads.tabs = Some(Tabs {
            models: FollowedModels::new(&self.linked, cx),
            limits: SubscriptionHandle::new(self.linked.client::<AccountLimitsClient>().heard(), cx),
            _chats: follow_list(chats, cx, |pane, list, cx| match list {
                Ok(Some(list)) => pane.set_chats(&list, cx),
                Ok(None) => {}
                Err(error) => {
                    cx.emit(PaneEvent::Error(couldnt_call("list the chats", error)));
                    cx.notify();
                }
            }),
        });
    }

    fn set_chats(&mut self, list: &Arc<ChatList>, cx: &mut Context<Self>) {
        // A file tab can outlive the transcript reader. Every chat here uses the same worktree.
        let changed =
            list.chats.iter().any(|row| self.row(&row.id).is_some_and(|previous| row.reply_seq > previous.reply_seq));
        let before = self.reads.list.replace(list.clone());
        if changed {
            self.turn_ended(cx);
        }
        self.leave_closed(&closed_between(before.as_deref(), list), before.as_deref(), cx);
        self.wind_cache_clock(cx);
        cx.notify();
    }

    pub(super) fn chat_changed(&mut self, cx: &mut Context<Self>) {
        let Some(reads) = self.reads.selected.clone() else { return };
        match reads.selected() {
            Ok(None) => {}
            Ok(Some(chat)) if chat.is_open() => {
                if !self.reads.open.as_ref().is_some_and(|old| Arc::ptr_eq(old, &chat)) {
                    self.set_chat(&chat, cx);
                }
                match reads.composer(&chat) {
                    Ok(_) => self.take_drafts_from_elsewhere(cx),
                    Err(error) => cx.emit(PaneEvent::Error(couldnt_call("load the draft", error))),
                }
            }
            Ok(Some(chat)) => {
                let closing = (chat.meta.id.clone(), chat.meta.closed_at_ms);
                if let Some(Link { proposal }) = self.reads.link.take() {
                    self.reopen_chat(closing, proposal, cx);
                } else if self.reads.reopening != Some(closing) {
                    self.leave_chat(reads.id(), cx);
                }
            }
            Err(rrpc::Error::Expired) => {
                if self.reads.link.is_some() {
                    cx.emit(PaneEvent::Error(couldnt_call("open the chat", rrpc::Error::Expired)));
                }
                self.leave_chat(reads.id(), cx);
            }
            Err(error) => {
                self.reads.clear_editor();
                cx.emit(PaneEvent::Error(couldnt_call("open the chat", error)));
                cx.notify();
            }
        }
    }

    /// The list can still have it.
    fn leave_chat(&mut self, id: &ChatId, cx: &mut Context<Self>) {
        let list = self.reads.list.clone();
        self.leave_closed(std::slice::from_ref(id), list.as_deref(), cx);
    }

    fn set_chat(&mut self, chat: &Arc<SelectedChat>, cx: &mut Context<Self>) {
        let link = self.reads.link.take();
        let first = self.reads.open.is_none();
        self.reads.open = Some(chat.clone());
        let new_view = self.transcript().is_none();
        if new_view {
            self.make_transcript(&chat.controls, cx);
            self.follow_start(cx);
        }
        if let Some(Link { proposal: Some(proposal) }) = link {
            self.open_linked_proposal(chat.id.clone(), proposal, cx);
        }
        self.sync_composer_state(&self.shown.all().clone());
        self.keep_speech_on_stop(&chat.id);
        if first {
            self.follow_answer(&chat.id, cx);
        }
        if new_view {
            cx.emit(PaneEvent::Showing);
        }
        self.showing_changed(cx);
        self.wind_cache_clock(cx);
        cx.notify();
    }
}
