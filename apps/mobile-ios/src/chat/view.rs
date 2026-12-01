//! The chat's own screen: its transcript, and the composer under it.

use client_core::records::Snapshot;
use client_core::{Agents, Hub, RecordsFeed, Round};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, Styled as _, Subscription, Task, Window, div,
};
use protocol::capability::output::TodoList;
use protocol::client::sessions::SessionEnsure;
use protocol::model::{Session, SessionId, Workspace, WorkspaceId};
use transcript::{Transcript, TranscriptEvent};

use super::chats::chats_menu;
use super::dictating::Dictation;
use super::draft::Kept;
use super::over::Over;
use super::reading::ChatReading;
use crate::chrome;
use crate::hub_link::Ready;

/// How far apart the lines of what's read in the chat are, from one's top to the next's: body text's, where nothing
/// sets them. The transcript takes them from what it's drawn in, where they'd otherwise be the golden ratio of the
/// handheld's rem rather than of its body text. *Not built:* the transcript taking its sizes from the foundations, as
/// `docs/spec/look.md` says, after which the chat needn't set them.
pub(super) fn prose_lines() -> Pixels {
    look::Type::Body.default_lines()
}

/// What the chat asks of the screen around it.
pub(crate) enum ChatEvent {
    Back,
    /// Show this workspace's chat instead, as the menu of a pull request the chat names asks.
    GoToWorkspace(WorkspaceId),
}

pub(crate) struct ChatView {
    pub(super) workspace: Workspace,
    /// What the chat, and what's open over it, are opened from, and what they ask the hub through.
    pub(super) hub: Hub,
    /// The hub's round when the chat last carried on on a connection, so it knows when the next has caught up.
    round: Round,
    /// What client-core holds of the hub's records, which follows the shown chat's subagents and proposals.
    pub(super) feed: RecordsFeed,
    /// What the hub says of each kind of agent, for the chat's to say what it can do.
    pub(super) agents: Agents,
    pub(super) shown: Option<Shown>,
    /// What a line in the chat opened over it.
    pub(super) over: Over,
    pub(super) composer: Entity<TextareaState>,
    /// What has the hub keep what's typed in it.
    pub(super) kept: Kept,
    /// Dictation into it.
    pub(super) dictation: Dictation,
    /// Whether the chat shown is being read.
    pub(super) read: ChatReading,
    /// Which list of models the picker offers, for an agent that discovers its models.
    pub(super) models: client_ui::FollowedModels,
    pub(super) error: Option<SharedString>,
    /// What to put in the composer, which needs a window to change: a draft the hub kept, or what was typed of a
    /// prompt that wasn't sent.
    pub(super) put_back: Option<String>,
    /// A chat being found, started or reopened, to show once the hub says it is.
    pub(super) opening: Option<Task<()>>,
    /// Whether anything's typed, which decides between Send and Stop.
    _typing: Subscription,
}

/// The chat being shown, as its record last said, and the subscription to what it says.
pub(super) struct Shown {
    pub(super) session: Session,
    pub(super) transcript: Entity<Transcript>,
    pub(super) todos: Option<TodoList>,
    pub(super) steps: client_ui::StepsTrayState,
    _events: Subscription,
}

impl EventEmitter<ChatEvent> for ChatView {}

impl ChatView {
    /// Opens `session`, or with none, joins or starts the workspace's chat, on the agent the hub would start one on.
    pub(crate) fn new(
        workspace: Workspace,
        session: Option<Session>,
        hub: Ready,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ChatView {
        // Return makes a new line: the on-screen keyboard's Return never arrives as Enter, so sending is a button.
        let composer = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).placeholder("Message the agent"));
        let typing = cx.subscribe(&composer, |chat, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                chat.keep_typed(false, cx);
                cx.notify();
            }
        });
        let Ready { hub, feed } = hub;
        let kept = Kept::new(hub.drafts());
        let dictation = Dictation::attach(&composer, window, cx);
        let agents = feed.snapshot().agents().clone();
        let mut chat = ChatView {
            workspace,
            round: hub.round(),
            hub,
            feed,
            agents,
            shown: None,
            over: Over::default(),
            composer,
            kept,
            dictation,
            read: ChatReading::new(window),
            models: client_ui::FollowedModels::default(),
            error: None,
            put_back: None,
            opening: None,
            _typing: typing,
        };
        match session {
            Some(session) => chat.show(session, cx),
            None => chat.ensure_chat(cx),
        }
        chat
    }

    /// Takes what the hub's records now say of the workspace, such as the title it gives it, of the chat, such as
    /// whether the agent is working, and of its agents. Once a new connection has caught up, as the hub's round says,
    /// a chat that couldn't be found or started on the last is asked for again. The transcript, and what's open over
    /// it, carry on by themselves, from the hub they were opened from.
    pub(crate) fn records_changed(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let round = self.hub.round();
        if std::mem::replace(&mut self.round, round) != round && self.shown.is_none() {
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
            shown.transcript.update(cx, |transcript, cx| transcript.records_changed(records, cx));
        }
        self.sync_steps(records, cx);
        self.take_draft_from_elsewhere(cx);
        self.showing_changed(cx);
        self.follow_models(false, cx);
        self.over_records_changed(records, cx);
        self.set_agents(records.agents(), cx);
    }

    /// The chat it shows, once it has one.
    pub(crate) fn session(&self) -> Option<&SessionId> {
        self.shown.as_ref().map(|shown| &shown.session.id)
    }

    /// What the hub says of its agents, which changes only with a new connection.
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

    /// The workspace whose chat it is.
    pub(crate) fn workspace(&self) -> &WorkspaceId {
        &self.workspace.id
    }

    /// What its header names it: the workspace, as its record last did.
    pub(crate) fn title(&self) -> &str {
        self.workspace.label()
    }

    /// What it says went wrong, while it says it.
    #[cfg(feature = "testing")]
    pub(crate) fn said(&self) -> Option<String> {
        self.error.as_ref().map(ToString::to_string)
    }

    #[cfg(feature = "testing")]
    pub(crate) fn typed(&self, cx: &App) -> String {
        self.composer.read(cx).value().to_string()
    }

    /// The phone's record of the chat it shows, which it decides whether it's read from.
    #[cfg(feature = "testing")]
    pub(crate) fn shown_record(&self) -> Option<&Session> {
        self.shown.as_ref().map(|shown| &shown.session)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn transcript(&self) -> Option<Entity<Transcript>> {
        self.shown.as_ref().map(|shown| shown.transcript.clone())
    }

    /// Another client, or whoever made this workspace, may be about to give it a chat, so this joins that rather than
    /// making a second.
    fn ensure_chat(&mut self, cx: &mut Context<Self>) {
        let (id, agent) = (self.workspace.id.clone(), self.agents.for_new_chat());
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

    /// Shows `session`, with what the hub kept of its composer, but for the first chat shown, which keeps what was
    /// typed while it was being found, if the hub has nothing for it.
    pub(super) fn show(&mut self, session: Session, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        let typed = !self.composer.read(cx).value().trim().is_empty();
        let keep_typed = self.shown.is_none() && typed && session.draft.text.is_empty();
        if !keep_typed {
            self.take_draft(&session);
        }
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
        self.shown = Some(Shown { session, transcript, todos, steps, _events: events });
        if keep_typed {
            self.keep_typed(true, cx);
        }
        self.showing_changed(cx);
        self.models.reset();
        self.follow_models(false, cx);
        cx.notify();
    }

    /// Says what went wrong, across the top of whichever screen is in front.
    pub(super) fn say(&mut self, message: &str, cx: &mut Context<Self>) {
        self.error = Some(message.to_string().into());
        cx.notify();
    }

    fn heard(&mut self, event: &TranscriptEvent, cx: &mut Context<Self>) {
        match event {
            TranscriptEvent::Error(message) => self.error = Some(message.clone().into()),
            // What was typed comes back when nothing new has been typed since, so it can be sent again.
            TranscriptEvent::NotSent { message, prompt } => {
                self.error = Some(message.clone().into());
                self.put_back = (self.composer.read(cx).value().is_empty()).then(|| prompt.text.clone());
            }
            // Drawn in the composer's place, or gone from it, which dictation follows.
            TranscriptEvent::Asking { .. } => self.showing_changed(cx),
            TranscriptEvent::GoToWorkspace { workspace } => {
                cx.emit(ChatEvent::GoToWorkspace(workspace.clone()));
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
            self.composer.update(cx, |composer, cx| composer.set_value(text, window, cx));
        }
        if let Some(over) = self.over_screen(window, cx) {
            return over;
        }
        let sheet = self.dictation_sheet(window, cx);
        let back = chrome::back().on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Back)));
        let title = SharedString::from(self.title().to_string());
        let branch = chrome::branch_under_name(&self.workspace);
        let body: AnyElement = match &self.shown {
            Some(shown) => read(&shown.transcript, cx),
            None => chrome::empty("Opening the chat", ""),
        };
        v_flex()
            .size_full()
            .child(
                chrome::header(title, branch, Some(back), Vec::new(), window, cx)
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
            .children(self.steps_tray(cx))
            .child(self.composer_row(crate::safe_area::insets(window, cx).effective().bottom, window, cx))
            .children(sheet)
            .into_any_element()
    }
}

/// A transcript to read, the chat's or a subagent's, with its lines set apart for reading at length.
pub(super) fn read(transcript: &Entity<Transcript>, cx: &App) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .line_height(prose_lines())
        .child(Transcript::drawn(transcript, cx))
        .into_any_element()
}
