use std::time::Duration;

use client_core::records::Snapshot;
use client_core::refusals::{couldnt, edited};
use client_transcript::{Transcript, TranscriptEvent};
use gpui_kit::{AppContext, Context, Window};
use protocol::client::chat_controls::ChatControlState;
use protocol::client::chats::{ChatCreate, ChatRename, ChatsClient};
use protocol::model::{AgentKind, ChatId};

use super::attaching::Composed;
use super::{Chat, Next, PaneEvent, Showing, WorkspacePane};
use crate::asking::{self, Question};
use crate::prompt_cache;
use crate::rename::{self, Renaming};

impl WorkspacePane {
    /// Whether an initial or user-requested chat creation is still awaiting the hub's reply.
    #[cfg(any(test, feature = "testing"))]
    pub fn creating_chat(&self) -> bool {
        self.creating_chat
    }

    pub fn new_chat(&mut self, cx: &mut Context<Self>) {
        let Some(tabs) = &self.reads.tabs else { return };
        let provider = &self.workspace().provider;
        let agent = self
            .controls()
            .map(|s| s.composer_selection().agent)
            .filter(|&kind| tabs.models.is_agent_available(kind, provider))
            .unwrap_or_else(|| tabs.models.default_agent(provider, self.records.snapshot().agents()));
        self.new_chat_with(agent, cx);
    }

    fn ensure_chat(&mut self, cx: &mut Context<Self>) {
        let Some(tabs) = &self.reads.tabs else { return };
        if self.creating_chat {
            return;
        }
        self.creating_chat = true;
        let agent = tabs.models.default_agent(&self.workspace().provider, self.records.snapshot().agents());
        let finding = self.linked.send(|api: ChatsClient| api.ensure_open(self.workspace().id.clone(), agent));
        cx.spawn(async move |this, cx| {
            // The list selects the initial chat. Its arrival must leave a file or terminal opened meanwhile in front.
            let found = edited(finding.await).map(|_| None);
            let _ = this.update(cx, |pane, cx| pane.chat_created(found, cx));
        })
        .detach();
    }

    fn new_chat_with(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        let request = client_core::new_chat_request(self.workspace().id.clone(), agent, self.controls());
        if self.creating_chat {
            self.chats_asked_for.push_back(request);
            return;
        }
        self.create_chat(request, cx);
    }

    fn create_chat(&mut self, request: ChatCreate, cx: &mut Context<Self>) {
        self.creating_chat = true;
        let creating = self.linked.create_chat(request);
        cx.spawn(async move |this, cx| {
            let created = creating.await.map(Some);
            let _ = this.update(cx, |pane, cx| pane.chat_created(created, cx));
        })
        .detach();
    }

    fn chat_created(&mut self, created: Result<Option<ChatId>, client_core::ClientError>, cx: &mut Context<Self>) {
        self.creating_chat = false;
        match created {
            Ok(Some(id)) => self.show_chat_once_open(id, None, cx),
            Ok(None) => {}
            Err(e) => cx.emit(PaneEvent::Error(couldnt("start a chat", &e))),
        }
        if let Some(request) = self.chats_asked_for.pop_front() {
            self.create_chat(request, cx);
        }
    }

    /// A link from another chat can still name a closed tab.
    pub fn go_to_chat(&mut self, id: ChatId, proposal: Option<client_ui::LinkedProposal>, cx: &mut Context<Self>) {
        match self.row(&id) {
            Some(chat) if !chat.is_open() => self.reopen_chat_at(id, proposal, cx),
            None if self.chat().is_none_or(|s| s.id != id) => {
                self.activate(id, cx);
                self.reads.link = Some(super::chat_reads::Link { proposal });
            }
            _ => self.activate_at(id, proposal, cx),
        }
    }

    pub(super) fn activate_at(
        &mut self,
        id: ChatId,
        proposal: Option<client_ui::LinkedProposal>,
        cx: &mut Context<Self>,
    ) {
        self.activate(id.clone(), cx);
        if let Some(proposal) = proposal {
            self.open_linked_proposal(id, proposal, cx);
        }
    }

    pub fn activate(&mut self, id: ChatId, cx: &mut Context<Self>) {
        if self.active.as_ref() != Some(&id) {
            self.select_chat(id, cx);
        }
        self.show_chat(cx);
    }

    fn select_chat(&mut self, id: ChatId, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        if let Some(current) = self.active.take() {
            let text = self.composer.text(cx);
            let draft = Composed { text, files: std::mem::take(&mut self.attached) };
            let kept = !draft.text.is_empty() || draft.files.has_items();
            self.held(&current).draft = kept.then_some(draft);
        }
        self.reads.clear_selection();
        self.model_picker = None;
        self.level_preview = None;
        self.active = Some(id);
        self.wind_cache_clock(cx);
        self.show_draft(cx);
    }

    pub(super) fn show_chat(&mut self, cx: &mut Context<Self>) {
        self.bring_to_front(Showing::Chat, cx);
    }

    /// Puts the active chat's draft in the composer once there's the window to do it with. Files can come for the chat
    /// between its being made active and this, such as with a prompt handed back, and they go after the draft's.
    fn show_draft(&mut self, cx: &mut Context<Self>) {
        let selected = self.active.clone();
        self.with_window(cx, move |t, window, cx| {
            if t.active != selected {
                return;
            }
            let draft = t.active.as_ref().and_then(|id| t.chats.get_mut(id)?.draft.take());
            let mut arrived = draft.is_none() && t.waiting.is_some();
            let draft = draft.or_else(|| t.waiting.take());
            let Composed { text, mut files } = draft.unwrap_or_default();
            let came = std::mem::take(&mut t.attached);
            arrived |= !came.is_empty();
            for problem in files.append(came) {
                cx.emit(PaneEvent::Error(problem));
            }
            t.attached = files;
            t.composer.restore_at_end(text, window, cx);
            // Only for what came with it, since the hub has the rest, and another client may have changed it since.
            if arrived {
                t.keep_typed(true, cx);
            }
        });
    }

    pub(super) fn sync_composer_state(&mut self, records: &Snapshot) {
        let Some(controls) = self.reads.open.as_ref().map(|chat| &chat.controls) else { return };
        if let Some(chat) = self.chats.get_mut(&controls.id) {
            chat.steps.sync(records.todos(&controls.id));
            chat.goal.sync(records, controls, self.linked.round());
        }
    }

    fn chat_file_links(&self, chat: &ChatId, cx: &Context<Self>) -> client_transcript::FileLinks {
        let links = Self::file_links(cx);
        if self.attachment_links_unsupported.is_some() {
            return links;
        }
        let (pane, chat_id) = (cx.weak_entity(), chat.clone());
        links.with_attachments(move |file, cx| {
            let _ = pane.update(cx, |pane, cx| pane.open_attachment(&chat_id, file, cx));
        })
    }

    pub(super) fn refresh_chat_file_links(&self, cx: &mut Context<Self>) {
        for (id, chat) in &self.chats {
            if let Some((view, _)) = &chat.transcript {
                let links = self.chat_file_links(id, cx);
                view.update(cx, |view, cx| view.set_file_links(links, cx));
            }
        }
    }

    pub(super) fn make_transcript(&mut self, controls: &ChatControlState, cx: &mut Context<Self>) {
        let (hub, records, feed) = (self.linked.clone(), self.shown.all().clone(), self.records.clone());
        let links = self.chat_file_links(&controls.id, cx);
        let view = cx.new(|cx| {
            let mut transcript = Transcript::new(hub, &feed, controls, cx).with_file_links(links);
            transcript.set_thinking_open(crate::settings::get(cx).always_expand_thinking, cx);
            transcript
        });
        Self::attach_transcript_hints(&view, cx);
        let chat = controls.id.clone();
        let events = cx.subscribe(&view, move |this, transcript, event: &TranscriptEvent, cx| match event {
            TranscriptEvent::Error(message) => cx.emit(PaneEvent::Error(message.clone())),
            TranscriptEvent::NotSent { message, prompt } => {
                this.give_back(Some(&chat), prompt.clone(), cx);
                cx.emit(PaneEvent::Error(message.clone()));
            }
            TranscriptEvent::Resend(prompt) => {
                this.give_back(Some(&chat), prompt.clone(), cx);
                this.with_window(cx, move |t, window, cx| {
                    if t.transcript().as_ref() == Some(&transcript) && t.showing() == Showing::Chat {
                        t.focus_composer(window, cx);
                    }
                });
            }
            TranscriptEvent::OpenSubagent { subagent, title } => {
                this.open_subagent_tab(chat.clone(), subagent.clone(), title.clone(), cx);
            }
            TranscriptEvent::OpenProposal { proposal } => this.open_proposal_tab(chat.clone(), proposal, true, cx),
            TranscriptEvent::ViewChanged => cx.notify(),
            TranscriptEvent::Asking { left } => {
                this.dictation_follows_its_composer(cx);
                if this.transcript().as_ref() == Some(&transcript) {
                    let left = left.clone();
                    this.with_window(cx, move |t, window, cx| t.follow_question(left.as_ref(), window, cx));
                }
                this.follow_answer(&chat, cx);
                cx.notify();
            }
            TranscriptEvent::Answering { at_once } => this.keep_answer(&chat, *at_once, cx),
            TranscriptEvent::GoTo(target) => cx.emit(PaneEvent::GoTo(target.clone())),
            TranscriptEvent::FindClosed => this.with_window(cx, |t, window, cx| t.focus_showing(window, cx)),
        });
        let chat_entry = self.chats.entry(controls.id.clone()).or_default();
        chat_entry.transcript = Some((view.clone(), events));
        // Only once the pane follows the transcript, since GPUI starts a subscription after what was emitted before it.
        view.update(cx, |transcript, cx| transcript.records_changed(&records, cx));
    }

    pub fn close_chat(&mut self, id: ChatId, window: &mut Window, cx: &mut Context<Self>) {
        let working = self.row(&id).is_some_and(|row| row.active);
        if !working {
            self.finish_closing(id, cx);
            return;
        }
        let asked = Question {
            id: "close-chat",
            title: "Close this chat?".into(),
            says: "Its agent is still working, and closing the chat stops it. The history stays.".into(),
            keep: "Cancel",
            act: "Close chat",
            removes: false,
        };
        let this = cx.weak_entity();
        asking::ask(asked, window, cx, move |_, cx| {
            let _ = this.update(cx, |t, cx| t.finish_closing(id.clone(), cx));
        });
    }

    fn finish_closing(&mut self, id: ChatId, cx: &mut Context<Self>) {
        let closing = self.linked.send(|api: ChatsClient| api.close(id));
        cx.spawn(async move |this, cx| {
            let result = closing.await;
            if matches!(result, Ok(Err(protocol::client::chats::ChatRefusal::Missing(_)))) {
                return;
            }
            if let Err(e) = edited(result) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(couldnt("close the chat", &e))));
            }
        })
        .detach();
    }

    pub(super) fn reopen_chat_at(
        &mut self,
        id: ChatId,
        proposal: Option<client_ui::LinkedProposal>,
        cx: &mut Context<Self>,
    ) {
        let reopening = self.linked.send(|api: ChatsClient| api.reopen(id.clone()));
        cx.spawn(async move |this, cx| {
            let reopened = edited(reopening.await);
            let _ = this.update(cx, |pane, cx| match reopened {
                Ok(()) => pane.show_chat_once_open(id, proposal, cx),
                Err(e) => cx.emit(PaneEvent::Error(couldnt("reopen the chat", &e))),
            });
        })
        .detach();
    }

    pub fn reopen_chat(&mut self, id: ChatId, cx: &mut Context<Self>) {
        self.reopen_chat_at(id, None, cx);
    }

    pub fn start_renaming_chat(&mut self, id: ChatId, current: &str, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        rename::open(Renaming::Chat, self.linked.clone(), current, window, cx, move |title, cx| {
            let _ = this.update(cx, |t, cx| t.rename_chat(id.clone(), title, cx));
        });
    }

    fn rename_chat(&mut self, id: ChatId, title: String, cx: &mut Context<Self>) {
        let renaming = self.linked.send(|api: ChatsClient| api.rename(ChatRename { id, title }));
        cx.spawn(async move |this, cx| {
            if let Some(why) = Renaming::Chat.failure(renaming.await) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(why)));
            }
        })
        .detach();
    }

    fn show_chat_once_open(&mut self, id: ChatId, proposal: Option<client_ui::LinkedProposal>, cx: &mut Context<Self>) {
        self.showing_next = Some(Next::Chat(id, proposal));
        self.show_next(cx);
    }

    /// Redraws the pane when the composer's line about the prompt cache next changes, then winds itself for the change
    /// after.
    pub(super) fn wind_cache_clock(&mut self, cx: &mut Context<Self>) {
        let now_ms = look::now_ms(cx);
        let records = self.shown.all();
        let wait_ms = self.chat().and_then(|chat| prompt_cache::composer_line_changes_in_ms(records, chat, now_ms));
        self.cache_clock = wait_ms.map(|wait_ms| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(wait_ms.unsigned_abs())).await;
                let _ = this.update(cx, |t, cx| {
                    t.wind_cache_clock(cx);
                    cx.notify();
                });
            })
        });
    }

    /// Starts one if none are left.
    pub(super) fn keep_active_valid(&mut self, was_open: &[ChatId], cx: &mut Context<Self>) {
        let Some(list) = &self.reads.list else { return };
        let next = super::chat_selection::selection(self.active.as_ref(), was_open, list);
        let gone: Vec<(ChatId, Chat)> = self
            .chats
            .extract_if(|id, _| Some(id) != next.as_ref() && !list.chats.iter().any(|s| s.id == *id && s.is_open()))
            .collect();
        for (id, chat) in gone {
            if let Some(draft) = chat.draft {
                self.let_go_of_files(&id, &draft.files);
            }
        }
        if next.is_some() && next == self.active {
            return;
        }
        if let Some(id) = self.active.take() {
            let files = std::mem::take(&mut self.attached);
            self.let_go_of_files(&id, &files);
        } else {
            let text = self.composer.text(cx);
            if !text.is_empty() && self.waiting.is_none() {
                self.waiting.get_or_insert_default().text = text;
            }
        }
        if let Some(id) = next {
            self.select_chat(id, cx);
        } else {
            self.reads.clear_selection();
            self.show_draft(cx);
            self.ensure_chat(cx);
        }
        if self.showing() == Showing::Chat {
            self.show_chat(cx);
        } else {
            self.showing_changed(cx);
        }
    }
}
