use client_core::records::Snapshot;
use client_core::{Agents, Hub, RecordsFeed, Round};
use client_transcript::{Transcript, TranscriptEvent};
use client_ui::references::Links;
use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, Styled as _, Subscription, Task, Window, div,
};
use protocol::capability::output::TodoList;
use protocol::client::sessions::SessionEnsure;
use protocol::model::{Session, SessionId, Workspace, WorkspaceId};

use super::changes::{Changes, ReturnToChat};
use super::chats::chats_menu;
use super::dictating::Dictation;
use super::draft::Kept;
use super::over::{Front, Over};
use super::reading::ChatReading;
use crate::chrome;
use crate::hub_link::Ready;

/// Set here, since the transcript takes them from what it's drawn in, which would give the golden ratio of the
/// handheld's rem rather than of body text. *Not built:* the transcript taking its sizes from the foundations.
pub(super) fn prose_lines(window: &Window) -> Pixels {
    look::Type::Body.default_lines(window)
}

pub(crate) enum ChatEvent {
    Back,
    GoTo(client_ui::Destination),
}

pub(crate) struct ChatView {
    pub(super) workspace: Workspace,
    pub(super) hub: Hub,
    round: Round,
    pub(super) feed: RecordsFeed,
    pub(super) agents: Agents,
    pub(super) shown: Option<Shown>,
    pub(super) over: Over,
    pub(super) changes: Entity<Changes>,
    _changes_events: Subscription,
    pub(super) pending_proposal: Option<(SessionId, client_ui::LinkedProposal)>,
    pub(super) composer: MessageEditor,
    pub(super) links: Links<()>,
    pub(super) kept: Kept,
    pub(super) dictation: Dictation,
    pub(super) read: ChatReading,
    pub(super) models: client_ui::FollowedModels,
    pub(super) error: Option<SharedString>,
    /// Put in the composer at the next draw, since changing it needs a window.
    pub(super) put_back: Option<String>,
    pub(super) opening: Option<Task<()>>,
}

pub(super) struct Shown {
    pub(super) session: Session,
    pub(super) selecting: bool,
    pub(super) picking_photos: Option<Task<()>>,
    pub(super) transcript: Entity<Transcript>,
    pub(super) todos: Option<TodoList>,
    pub(super) goal: client_ui::goals::Bar,
    pub(super) steps: client_ui::StepsTrayState,
    _events: Subscription,
}

impl EventEmitter<ChatEvent> for ChatView {}

impl ChatView {
    /// With no `session`, joins or starts the workspace's chat.
    pub(crate) fn new(
        workspace: Workspace,
        session: Option<Session>,
        hub: Ready,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ChatView {
        // Return makes a new line: the on-screen keyboard's Return never arrives as Enter, so sending is a button.
        let options = MessageOptions::new(dictation_ui::Place::Composer, "Message the agent", 1..=6)
            .enter_inserts_newline()
            .autocorrect_sentences()
            .dictation_enabled(false);
        let typing = |chat: &mut Self, _: &_, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>| {
            if matches!(event, InputEvent::Change) {
                if let Some(shown) = &mut chat.shown {
                    shown.goal.typed();
                }
                chat.keep_typed(false, cx);
                cx.notify();
            }
        };
        let composer = MessageEditor::new(options, Self::composer_about, Self::dictated, typing, window, cx);
        let Ready { hub, feed } = hub;
        let links = Links::for_editor(cx);
        links.follow_records(feed.clone());
        let kept = Kept::new(hub.drafts());
        let agents = feed.snapshot().agents().clone();
        let changes = cx.new(|cx| Changes::new(&workspace, hub.clone(), &feed, window, cx));
        let changes_events = cx.subscribe(&changes, |chat, _, _: &ReturnToChat, cx| {
            chat.over.put_behind();
            chat.showing_changed(cx);
            cx.notify();
        });
        let models = client_ui::FollowedModels::new(&hub, cx);
        let mut chat = ChatView {
            changes,
            _changes_events: changes_events,
            workspace,
            round: hub.round(),
            hub,
            feed,
            agents,
            shown: None,
            over: Over::default(),
            pending_proposal: None,
            composer,
            kept,
            dictation: Dictation::default(),
            links,
            read: ChatReading::new(window, cx),
            models,
            error: None,
            put_back: None,
            opening: None,
        };
        match session {
            Some(session) if !session.is_open() => chat.reopen(session.id, cx),
            Some(session) => chat.show(session, cx),
            None => chat.ensure_chat(cx),
        }
        chat
    }

    /// Once a new connection has caught up, as the hub's round says, a chat that couldn't be found or started is asked
    /// for again.
    pub(crate) fn records_changed(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        self.links.records_changed(records, cx);
        let round = self.hub.round();
        let reconnected = std::mem::replace(&mut self.round, round) != round;
        let reviewing = self.over.front == Front::Changes;
        if self.changes.update(cx, |changes, cx| changes.sync(records, reconnected, reviewing, cx)) {
            cx.notify();
        }
        if reconnected && self.shown.is_none() {
            self.error = None;
            self.ensure_chat(cx);
        }
        if let Some(workspace) = records.workspace(&self.workspace.id)
            && *workspace != self.workspace
        {
            self.workspace = workspace.clone();
            cx.notify();
        }
        if let Some(shown) = &mut self.shown {
            if let Some(session) = records.session(&shown.session.id) {
                shown.session.clone_from(session);
            }
            if shown.goal.sync(records, &shown.session, self.hub.round()) {
                cx.notify();
            }
            shown.transcript.update(cx, |transcript, cx| transcript.records_changed(records, cx));
        }
        self.sync_steps(records, cx);
        self.take_draft_from_elsewhere(reconnected, cx);
        self.showing_changed(cx);
        self.over_records_changed(records, cx);
        self.set_agents(records.agents(), cx);
    }

    pub(crate) fn session(&self) -> Option<&SessionId> {
        self.shown.as_ref().map(|shown| &shown.session.id)
    }

    fn set_agents(&mut self, agents: &Agents, cx: &mut Context<Self>) {
        if self.agents == *agents {
            return;
        }
        self.agents = agents.clone();
        if let Some(shown) = &self.shown {
            let agent = self.agents.of(shown.session.agent);
            shown.transcript.update(cx, |transcript, cx| transcript.set_agent(agent, cx));
        }
    }

    pub(crate) fn workspace(&self) -> &WorkspaceId {
        &self.workspace.id
    }

    pub(crate) fn title(&self) -> &str {
        self.workspace.label()
    }

    #[cfg(feature = "testing")]
    pub(crate) fn said(&self) -> Option<String> {
        self.error.as_ref().map(ToString::to_string)
    }

    #[cfg(feature = "testing")]
    pub(crate) fn typed(&self, cx: &App) -> String {
        self.composer.text(cx)
    }

    #[cfg(feature = "testing")]
    pub(crate) fn shown_record(&self) -> Option<&Session> {
        self.shown.as_ref().map(|shown| &shown.session)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn transcript(&self) -> Option<Entity<Transcript>> {
        self.shown.as_ref().map(|shown| shown.transcript.clone())
    }

    pub(super) fn default_agent(&self) -> protocol::model::AgentKind {
        self.models.default_agent(&self.workspace.provider, &self.agents)
    }

    /// Another client, or whoever made this workspace, may be about to give it a chat, so this joins that rather than
    /// making a second.
    fn ensure_chat(&mut self, cx: &mut Context<Self>) {
        let (id, agent) = (self.workspace.id.clone(), self.default_agent());
        let found = self.hub.ask(SessionEnsure { workspace_id: id, agent });
        self.opening = Some(cx.spawn(async move |this, cx| {
            let found = found.recv().await;
            let _ = this.update(cx, |chat, cx| {
                chat.opening = None;
                match found {
                    Ok(session) => chat.show(session, cx),
                    Err(e) => chat.error = Some(format!("Couldn't open a chat: {e}").into()),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn show(&mut self, session: Session, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        let opening = self.shown.is_none();
        let pasted = std::mem::take(&mut self.kept.files);
        let (hub, records, feed) = (self.hub.clone(), self.feed.snapshot(), self.feed.clone());
        let agent = self.agents.of(session.agent);
        let transcript = cx.new(|cx| {
            let mut transcript = Transcript::new(hub, &feed, &session, cx);
            transcript.set_agent(agent, cx);
            transcript.records_changed(&records, cx);
            transcript
        });
        let events = cx.subscribe(&transcript, |chat, _, event: &TranscriptEvent, cx| chat.heard(event, cx));
        let todos = records.todos(&session).filter(|list| !list.items.is_empty()).cloned();
        let mut steps = client_ui::StepsTrayState::default();
        steps.sync(todos.as_ref());
        let mut goal = client_ui::goals::Bar::default();
        goal.sync(&records, &session, self.hub.round());
        self.shown = Some(Shown {
            session,
            selecting: false,
            picking_photos: None,
            transcript,
            todos,
            steps,
            goal,
            _events: events,
        });
        if let Some((id, proposal)) = self.pending_proposal.take() {
            self.open_linked_proposal(id, proposal, cx);
        }
        self.take_draft(cx);
        if opening {
            if self.put_back.as_deref() == Some("") && !self.composer.text(cx).trim().is_empty() {
                self.put_back = None;
            }
            for problem in self.kept.files.append(pasted) {
                self.say(&problem, cx);
            }
            self.keep_typed(true, cx);
        }
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn say(&mut self, message: &str, cx: &mut Context<Self>) {
        self.error = Some(message.to_string().into());
        cx.notify();
    }

    fn heard(&mut self, event: &TranscriptEvent, cx: &mut Context<Self>) {
        match event {
            TranscriptEvent::Error(message) => self.error = Some(message.clone().into()),
            TranscriptEvent::NotSent { message, prompt } => {
                let mut problems = vec![message.clone()];
                problems.extend(self.kept.files.put_back(prompt.files.clone()));
                self.error = Some(problems.join("\n").into());
                if !prompt.text.is_empty() {
                    let since = self.put_back.take().unwrap_or_else(|| self.composer.text(cx));
                    self.put_back = Some(client_ui::attached::joined(prompt.text.clone(), &since));
                }
                self.keep_typed(true, cx);
            }
            // Drawn in the composer's place, or gone from it, which dictation follows.
            TranscriptEvent::Asking { .. } => self.showing_changed(cx),
            TranscriptEvent::GoTo(target) => {
                cx.emit(ChatEvent::GoTo(target.clone()));
                return;
            }
            TranscriptEvent::OpenSubagent { subagent, title } => {
                self.open_subagent(subagent.clone(), title.clone(), cx);
            }
            TranscriptEvent::OpenProposal { proposal } => self.open_proposal(proposal, cx),
            TranscriptEvent::TurnEnded | TranscriptEvent::Answering { .. } | TranscriptEvent::FindClosed => return,
        }
        cx.notify();
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(text) = self.put_back.take() {
            self.composer.restore(text, 0, window, cx);
        }
        if let Some(over) = self.over_screen(window, cx) {
            return over;
        }
        let sheet = self.dictation_sheet(window, cx);
        let back = chrome::back(cx, |_, _, cx| cx.emit(ChatEvent::Back));
        let title = SharedString::from(self.title().to_string());
        let branch = chrome::branch_under_name(&self.workspace);
        let body: AnyElement = match &self.shown {
            Some(shown) => read(&shown.transcript, window, cx),
            None => chrome::empty("Opening the chat", ""),
        };
        v_flex()
            .size_full()
            .child(
                chrome::header(title, branch, Some(&back), Vec::new(), window, cx)
                    .transparent()
                    .when(self.shown.is_some(), |bar| bar.menu("chats", chats_menu(cx.weak_entity()))),
            )
            .when_some(self.error.clone(), |d, error| {
                let answer = Self::answer_to(&error);
                let banner = chrome::error(error);
                d.child(match answer {
                    Some(answer) => banner.answer(answer),
                    None => banner,
                })
            })
            .child(body)
            .children(self.goal_heading(window, cx))
            .children(self.steps_tray(window, cx))
            .children(self.changes_row(window, cx))
            .child(self.composer_row(crate::safe_area::insets(window, cx).effective().bottom, window, cx))
            .children(sheet)
            .into_any_element()
    }
}

pub(super) fn read(transcript: &Entity<Transcript>, window: &Window, cx: &App) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .line_height(prose_lines(window))
        .child(Transcript::drawn(transcript, cx))
        .into_any_element()
}
