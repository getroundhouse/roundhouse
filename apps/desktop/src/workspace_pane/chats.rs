use std::time::Duration;

use client_core::ClientError;
use client_core::records::{InWorkspace, Snapshot};
use client_transcript::{Transcript, TranscriptEvent};
use gpui_kit::{AppContext, Context, Result, Window};
use protocol::client::sessions::{SessionClose, SessionCreate, SessionEnsure, SessionRename, SessionReopen};
use protocol::client::titles::ChatsClient;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Session, SessionId};

use super::attaching::Composed;
use super::{Chat, Next, PaneEvent, Showing, WorkspacePane};
use crate::asking::{self, Question};
use crate::prompt_cache;
use crate::rename::{self, Renaming};

/// It counts from the chats open before, since one closed before anything was sent in it is deleted, and so is in
/// neither list now.
pub(super) fn neighbor(was_open: &[SessionId], gone: &SessionId, open: &[SessionId]) -> Option<SessionId> {
    let at = was_open.iter().position(|id| id == gone).unwrap_or(0);
    let still_open_before = was_open[..at].iter().filter(|id| open.contains(id)).count();
    open.get(still_open_before).or_else(|| open.last()).cloned()
}

impl WorkspacePane {
    /// Whether an initial or user-requested chat creation is still awaiting the hub's reply.
    #[cfg(any(test, feature = "testing"))]
    pub fn creating_chat(&self) -> bool {
        self.creating_chat
    }

    /// Another client, or whoever is making this workspace, may be about to give it a chat, so this joins that rather
    /// than making a second.
    pub(super) fn ensure_chat(&mut self, cx: &mut Context<Self>) {
        if self.creating_chat {
            return;
        }
        self.creating_chat = true;
        let (id, agent) = (self.workspace().id.clone(), self.new_chat_agent());
        let finding = self.linked.ask(SessionEnsure { workspace_id: id, agent });
        cx.spawn(async move |this, cx| {
            let found = finding.recv().await;
            let _ = this.update(cx, |t, cx| t.chat_created(found, cx));
        })
        .detach();
    }

    pub fn new_chat(&mut self, cx: &mut Context<Self>) {
        let provider = &self.workspace().provider;
        let agent = self
            .session()
            .map(|s| s.composer_selection().agent)
            .filter(|&kind| self.model_lookup.is_agent_available(kind, provider))
            .unwrap_or_else(|| self.new_chat_agent());
        self.new_chat_with(agent, cx);
    }

    /// Every request makes a chat, as `Cmd-T` opens a tab every time elsewhere. One made while another is on its way
    /// waits for it.
    pub(super) fn new_chat_with(&mut self, agent: protocol::model::AgentKind, cx: &mut Context<Self>) {
        if self.creating_chat {
            self.chats_asked_for.push_back(agent);
            return;
        }
        self.creating_chat = true;
        let id = self.workspace().id.clone();
        let options = client_core::new_chat_settings(self.session(), agent);
        let client_request_id = Some(client_core::new_request_id());
        let creating = self.linked.ask(SessionCreate { workspace_id: id, agent, settings: options, client_request_id });
        cx.spawn(async move |this, cx| {
            let created = creating.recv().await;
            let _ = this.update(cx, |t, cx| t.chat_created(created, cx));
        })
        .detach();
    }

    fn chat_created(&mut self, created: Result<Session, client_core::ClientError>, cx: &mut Context<Self>) {
        self.creating_chat = false;
        match created {
            Ok(session) => self.show_chat_once_open(session.id, None, cx),
            Err(e) => cx.emit(PaneEvent::Error(client_core::refusals::couldnt("start a chat", &e))),
        }
        if let Some(agent) = self.chats_asked_for.pop_front() {
            self.new_chat_with(agent, cx);
        }
    }

    /// A link from another chat can still name a closed tab.
    pub fn go_to_chat(&mut self, id: SessionId, proposal: Option<client_ui::LinkedProposal>, cx: &mut Context<Self>) {
        if self.shown.session(&id).is_some_and(|chat| !chat.is_open()) {
            self.reopen_chat_at(id, proposal, cx);
        } else {
            self.activate_at(id, proposal, cx);
        }
    }

    pub(super) fn activate_at(
        &mut self,
        id: SessionId,
        proposal: Option<client_ui::LinkedProposal>,
        cx: &mut Context<Self>,
    ) {
        self.activate(id.clone(), cx);
        if let Some(proposal) = proposal {
            self.open_linked_proposal(id, proposal, cx);
        }
    }

    pub fn activate(&mut self, id: SessionId, cx: &mut Context<Self>) {
        if self.active.as_ref() == Some(&id) {
            self.show_chat(cx);
            return;
        }
        self.end_dictation(cx);
        if let Some(current) = self.active.take() {
            let text = self.composer.text(cx);
            let draft = Composed { text, files: std::mem::take(&mut self.attached) };
            let kept = !draft.text.is_empty() || draft.files.has_items();
            self.held(&current).draft = kept.then_some(draft);
        }
        if self.chats.get(&id).is_none_or(|chat| chat.transcript.is_none())
            && let Some(session) = self.shown.session(&id).cloned()
        {
            self.make_transcript(&session, cx);
        }
        self.model_picker = None;
        self.level_preview = None;
        self.active = Some(id);
        self.wind_cache_clock(cx);
        self.show_draft(cx);
        self.show_chat(cx);
    }

    pub(super) fn show_chat(&mut self, cx: &mut Context<Self>) {
        self.bring_to_front(Showing::Chat, cx);
    }

    /// Puts the active chat's draft in the composer once there's the window to do it with. Files can come for the chat
    /// between its being made active and this, such as with a prompt handed back, and they go after the draft's.
    fn show_draft(&mut self, cx: &mut Context<Self>) {
        self.with_window(cx, |t, window, cx| {
            let draft = t.active.as_ref().and_then(|id| t.chats.get_mut(id)?.draft.take());
            let mut arrived = false;
            let draft = draft.or_else(|| {
                let waiting = t.waiting.take()?;
                if let Some(chat) = t.active.clone().filter(|_| waiting.to_plan) {
                    t.want_plan_mode(chat, true, cx);
                }
                arrived = true;
                Some(waiting.draft)
            });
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
        for (id, chat) in &mut self.chats {
            let session = self.shown.session(id);
            chat.steps.sync(session.and_then(|s| records.todos(s)));
            if let Some(session) = session {
                chat.goal.sync(records, session, self.linked.round());
            }
        }
    }

    fn chat_file_links(&self, chat: &SessionId, cx: &Context<Self>) -> client_transcript::FileLinks {
        let links = Self::file_links(cx);
        if self.attachment_links_unsupported.is_some() {
            return links;
        }
        let (pane, session_id) = (cx.weak_entity(), chat.clone());
        links.with_attachments(move |file, cx| {
            let _ = pane.update(cx, |pane, cx| pane.open_attachment(&session_id, file, cx));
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

    fn make_transcript(&mut self, session: &Session, cx: &mut Context<Self>) {
        let (hub, records, feed) = (self.linked.clone(), self.shown.all().clone(), self.records.clone());
        let links = self.chat_file_links(&session.id, cx);
        let view = cx.new(|cx| {
            let mut transcript = Transcript::new(hub, &feed, session, cx).with_file_links(links);
            transcript.set_thinking_open(crate::settings::get(cx).always_expand_thinking, cx);
            transcript
        });
        Self::attach_transcript_hints(&view, cx);
        let chat = session.id.clone();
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
            TranscriptEvent::ViewChanged => {
                this.keep_speech_on_stop(&chat, cx);
                this.keep_edit_valid(cx);
                cx.notify();
            }
            TranscriptEvent::TurnEnded => this.turn_ended(cx),
            TranscriptEvent::Asking { left } => {
                this.dictation_follows_its_composer(cx);
                if this.transcript().as_ref() == Some(&transcript) {
                    let left = left.clone();
                    this.with_window(cx, move |t, window, cx| t.follow_question(left.as_ref(), window, cx));
                }
                this.take_answer(&chat, cx);
                cx.notify();
            }
            TranscriptEvent::Answering { at_once } => this.keep_answer(&chat, *at_once, cx),
            TranscriptEvent::GoTo(target) => cx.emit(PaneEvent::GoTo(target.clone())),
            TranscriptEvent::FindClosed => this.with_window(cx, |t, window, cx| t.focus_showing(window, cx)),
        });
        let todos = records.todos(session).cloned();
        let chat_entry = self.chats.entry(session.id.clone()).or_default();
        chat_entry.goal.sync(&records, session, self.linked.round());
        chat_entry.transcript = Some((view.clone(), events));
        chat_entry.steps.sync(todos.as_ref());
        // Only once the pane follows the transcript, since GPUI starts a subscription after what was emitted before it.
        view.update(cx, |transcript, cx| transcript.records_changed(&records, cx));
    }

    pub fn close_chat(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let working = self.shown.session(&id).is_some_and(Session::has_work_going_on);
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

    fn finish_closing(&mut self, id: SessionId, cx: &mut Context<Self>) {
        let closing = self.linked.ask(SessionClose { id });
        cx.spawn(async move |this, cx| {
            let closed = closing.recv().await;
            let _ = this.update(cx, |_, cx| match closed {
                // Deleted already, because nothing was sent in it, so closing it again has nothing left to do.
                Ok(_) | Err(ClientError::Api(ApiError { code: ErrorCode::NotFound, .. })) => {}
                Err(e) => cx.emit(PaneEvent::Error(client_core::refusals::couldnt("close the chat", &e))),
            });
        })
        .detach();
    }

    pub fn reopen_chat(&mut self, id: SessionId, cx: &mut Context<Self>) {
        self.reopen_chat_at(id, None, cx);
    }

    fn reopen_chat_at(&mut self, id: SessionId, proposal: Option<client_ui::LinkedProposal>, cx: &mut Context<Self>) {
        let reopening = self.linked.ask(SessionReopen { id });
        cx.spawn(async move |this, cx| {
            let reopened = reopening.recv().await;
            let _ = this.update(cx, |t, cx| match reopened {
                Ok(session) => t.show_chat_once_open(session.id, proposal, cx),
                Err(e) => cx.emit(PaneEvent::Error(client_core::refusals::couldnt("reopen the chat", &e))),
            });
        })
        .detach();
    }

    pub fn start_renaming_chat(&mut self, id: SessionId, current: &str, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        rename::open(Renaming::Chat, self.linked.clone(), current, window, cx, move |title, cx| {
            let _ = this.update(cx, |t, cx| t.rename_chat(id.clone(), title, cx));
        });
    }

    fn rename_chat(&mut self, id: SessionId, title: String, cx: &mut Context<Self>) {
        let renaming = self.linked.send(|api: ChatsClient| api.rename(SessionRename { id, title }));
        cx.spawn(async move |this, cx| {
            if let Some(why) = Renaming::Chat.failure(renaming.await) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(why)));
            }
        })
        .detach();
    }

    /// It may be open already, since client-core takes in the record a reply carries before the reply comes.
    fn show_chat_once_open(
        &mut self,
        id: SessionId,
        proposal: Option<client_ui::LinkedProposal>,
        cx: &mut Context<Self>,
    ) {
        self.showing_next = Some(Next::Chat(id, proposal));
        self.show_next(cx);
    }

    pub(super) fn set_sessions(&mut self, earlier: &InWorkspace, cx: &mut Context<Self>) {
        let was_open = earlier.sessions().iter().filter(|s| s.is_open()).map(|s| s.id.clone());
        let was_open: Vec<SessionId> = was_open.collect();
        // While the chat that shows is still the one that did, so a draft for the chat that shows next goes to it.
        self.take_drafts_from_elsewhere(cx);
        self.keep_active_valid(&was_open, cx);
        self.keep_subagent_tab_valid(cx);
        self.keep_proposal_tab_valid(cx);
        self.showing_changed(cx);
        self.wind_cache_clock(cx);
        cx.notify();
    }

    /// Redraws the pane when the composer's line about the prompt cache next changes, then winds itself for the change
    /// after.
    fn wind_cache_clock(&mut self, cx: &mut Context<Self>) {
        let now_ms = look::now_ms(cx);
        let records = self.shown.all();
        let wait_ms =
            self.session().and_then(|session| prompt_cache::composer_line_changes_in_ms(records, session, now_ms));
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
    fn keep_active_valid(&mut self, was_open: &[SessionId], cx: &mut Context<Self>) {
        let open: Vec<SessionId> = self.open_sessions().map(|s| s.id.clone()).collect();
        // A chat that's gone takes everything the pane held for it, rather than going to the chat that shows instead.
        let gone: Vec<(SessionId, Chat)> = self.chats.extract_if(|id, _| !open.contains(id)).collect();
        for (id, chat) in gone {
            if let Some(draft) = chat.draft {
                self.let_go_of_files(&id, &draft.files);
            }
        }
        if self.active.as_ref().is_some_and(|id| open.contains(id)) {
            return;
        }
        if let Some(id) = self.active.clone() {
            let files = std::mem::take(&mut self.attached);
            self.let_go_of_files(&id, &files);
        }
        let next = match self.active.take() {
            Some(gone) => neighbor(was_open, &gone, &open),
            None => open.first().cloned(),
        };
        if let Some(id) = next {
            self.activate(id, cx);
        } else {
            self.show_draft(cx);
            self.show_chat(cx);
            self.ensure_chat(cx);
        }
    }
}
