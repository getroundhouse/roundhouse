use std::rc::Rc;
use std::sync::Arc;

use client_core::SelectedChat;
use client_ui::{FollowedModels, SubscriptionHandle};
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

    pub(super) queue: Option<super::queue::Following>,
    pub(super) draft_ready: bool,
    pub(super) tabs: Option<Tabs>,
    pub(super) selected: Option<(Rc<client_ui::EditorReads>, Task<()>)>,
    pub(super) decision: Option<(client_core::ListWatch<protocol::client::chat_drafts::KeptDecision>, Task<()>)>,
}

pub(super) struct Tabs {
    pub(super) models: FollowedModels,
    pub(super) limits: SubscriptionHandle<Heard>,
    chats: client_core::ListWatch<ChatList>,
    _changes: Task<()>,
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
            self.follow_chat(&id, cx);
        }
        self.sync_queue(cx);
    }

    fn follow_chats(&mut self, cx: &mut Context<Self>) {
        let chats = self.linked.chat_list(&self.workspace().id);
        let changed = chats.changed().clone();
        let follow = cx.spawn(async move |this, cx| {
            loop {
                let updated = this.update(cx, |pane, cx| {
                    let Some(tabs) = &pane.reads.tabs else { return };
                    match tabs.chats.fresh() {
                        Ok(Some(list)) => pane.set_chats(list, cx),
                        Ok(None) => {}
                        Err(error) => {
                            cx.emit(PaneEvent::Error(client_core::refusals::couldnt_call("list the chats", error)));
                            cx.notify();
                        }
                    }
                });
                if updated.is_err() || changed.recv_async().await.is_err() {
                    break;
                }
            }
        });
        self.reads.tabs = Some(Tabs {
            models: FollowedModels::new(&self.linked, cx),
            limits: SubscriptionHandle::new(self.linked.client::<AccountLimitsClient>().heard(), cx),
            chats,
            _changes: follow,
        });
    }

    fn set_chats(&mut self, list: Arc<ChatList>, cx: &mut Context<Self>) {
        let was_open: Vec<_> = self.open_chats().map(|s| s.id.clone()).collect();
        // A file tab can outlive the transcript reader. Every chat here uses the same worktree.
        let changed =
            list.chats.iter().any(|row| self.row(&row.id).is_some_and(|previous| row.reply_seq > previous.reply_seq));
        self.reads.list = Some(list);
        if changed {
            self.turn_ended(cx);
        }
        self.show_next(cx);
        self.keep_active_valid(&was_open, cx);
        self.keep_subagent_tab_valid(cx);
        self.keep_proposal_tab_valid(cx);
        self.wind_cache_clock(cx);
        cx.notify();
    }

    /// Switching drops the previous task. A link can open the chat before the tabs arrive.
    fn follow_chat(&mut self, id: &ChatId, cx: &mut Context<Self>) {
        let watch = Rc::new(client_ui::EditorReads::new(&self.linked, &self.workspace().id, id));
        let id = id.clone();
        self.reads.selected = Some((
            watch.clone(),
            cx.spawn(async move |this, cx| {
                loop {
                    let updated = this.update(cx, |pane, cx| {
                        if !pane.reads.selected.as_ref().is_some_and(|(selected, _)| Rc::ptr_eq(selected, &watch)) {
                            return;
                        }
                        match watch.selected() {
                            Ok(Some(chat)) => {
                                if !pane.reads.open.as_ref().is_some_and(|old| Arc::ptr_eq(old, &chat)) {
                                    pane.set_chat(&chat, cx);
                                }
                                if let Err(error) = watch.composer(&chat) {
                                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt_call(
                                        "load the draft",
                                        error,
                                    )));
                                } else {
                                    pane.take_drafts_from_elsewhere(cx);
                                }
                            }
                            Ok(None) => {}
                            Err(error) => {
                                pane.reads.clear_editor();
                                if pane.reads.link.take().is_some() && pane.row(&id).is_none() {
                                    pane.active = None;
                                    pane.reads.clear_selection();
                                    pane.keep_active_valid(&[], cx);
                                }
                                cx.emit(PaneEvent::Error(client_core::refusals::couldnt_call("open the chat", error)));
                                cx.notify();
                            }
                        }
                    });
                    if updated.is_err() || watch.changed().await.is_err() {
                        break;
                    }
                }
            }),
        ));
    }

    fn set_chat(&mut self, chat: &Arc<SelectedChat>, cx: &mut Context<Self>) {
        let link = self.reads.link.take();
        if !chat.is_open() {
            if let Some(Link { proposal }) = link {
                self.reopen_chat_at(chat.id.clone(), proposal, cx);
            }
            return;
        }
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
