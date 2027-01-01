use client_core::chat_waits::StopOffer;
use client_core::refusals::worded;
use client_ui::{MessageEditor, MessageOptions, PromptLayout, plan_mode};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Context, Div, IntoElement, ParentElement, Styled, Window, div};
use look::{InRegion as _, Region};
use protocol::capability::approvals::ApprovalMode;
use protocol::client::chat_controls::ChatControlsClient;
use protocol::model::{AgentKind, ChatId};
use protocol::prompt::{Prompt, says_or_carries};

use super::{PaneEvent, WorkspacePane};
use crate::StopAgent;
use crate::composing::{ModelHost as _, NewPrompt, Plan};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hub {
    Here,
    /// The app is connecting to one again, with the pane still on screen.
    Away,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Submission {
    Send,
    Queue,
}

/// While the agent works, Enter steers it, and Cmd-Enter queues what's typed for after it finishes.
pub(super) fn new_input(
    continuing: Option<gpui_kit::Entity<gpui_kit::component::input::TextareaState>>,
    window: &mut Window,
    cx: &mut Context<WorkspacePane>,
) -> MessageEditor {
    let changed =
        |this: &mut WorkspacePane, _: &_, event: &InputEvent, window: &mut Window, cx: &mut Context<WorkspacePane>| {
            match event {
                InputEvent::PressEnter { shift: false, secondary } => {
                    let queue = *secondary && this.controls().is_some_and(|s| s.in_turn() || s.activity.has_tasks);
                    this.submit(if queue { Submission::Queue } else { Submission::Send }, window, cx);
                }
                InputEvent::Change => {
                    if !this.can_edit() {
                        return;
                    }
                    this.keep_typed(false, cx);
                    if let Some(chat) = this.active.as_ref().and_then(|id| this.chats.get_mut(id)) {
                        chat.goal.typed();
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { shift: true, .. } | InputEvent::Focus | InputEvent::Blur => {}
            }
        };
    let options = MessageOptions::new(dictation_ui::Place::Composer, "Ask the agent to do something", 1..=12);
    let options = if let Some(input) = continuing { options.continuing(input) } else { options };
    MessageEditor::new(options, WorkspacePane::composer_about, WorkspacePane::dictation_event, changed, window, cx)
}

impl WorkspacePane {
    /// Until a new connection has caught up, nothing typed is sent: the hub may be one that's being stopped, which
    /// would take a prompt and then cut its agent off.
    pub fn hub_went_away(&mut self, cx: &mut Context<Self>) {
        self.model_picker = None;
        self.hub = Hub::Away;
        cx.notify();
    }

    /// A restored composer stays editable during a reconnect, even after closing Settings.
    pub(super) fn can_edit(&self) -> bool {
        self.reads.draft_ready
            || (self.hub == Hub::Away
                && self.active.as_ref().and_then(|id| self.chats.get(id)).is_some_and(|chat| chat.restored))
    }

    /// Shows the chat, then has `write` change its draft. `again` is what to do once a draft that's still loading has.
    pub(super) fn write_in_draft(
        &mut self,
        again: &'static str,
        cx: &mut Context<Self>,
        write: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.show_chat(cx);
        let chat = self.active.clone();
        self.with_window(cx, move |t, window, cx| {
            if t.active != chat {
                return;
            }
            if !t.can_edit() {
                return cx.emit(PaneEvent::Error(format!("Wait for the draft to load, then {again}.")));
            }
            write(t, window, cx);
            t.keep_typed(true, cx);
        });
    }

    /// Adds `text` to the composer on a new line, and shows the chat with the composer ready to say more.
    pub(super) fn add_to_composer(&mut self, text: String, cx: &mut Context<Self>) {
        self.write_in_draft("add the comment again", cx, move |t, window, cx| {
            let typed = t.composer.text(cx);
            let joined = if typed.trim().is_empty() { text } else { format!("{}\n{text}", typed.trim_end()) };
            t.composer.restore_at_end(joined, window, cx);
        });
    }

    fn ready_to_send(&self) -> bool {
        self.reads.draft_ready
            && self.hub == Hub::Here
            && self.controls().is_some_and(|controls| {
                self.chats
                    .get(&controls.id)
                    .is_some_and(|chat| chat.restoring.is_none() && !chat.settings.waiting(controls))
            })
    }

    pub(super) fn submit(&mut self, how: Submission, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready_to_send() || (how == Submission::Send && self.stop_offer().blocks_send()) {
            return;
        }
        let text = self.composer.text(cx);
        let content = says_or_carries(&text, self.attached.len());
        if self.after_dictation.wait(&self.composer.dictation, content, how, cx) || !content {
            return;
        }
        let goal = match how {
            Submission::Send => self.submit_goal(&text, window, cx),
            Submission::Queue => self.cannot_queue_goal(&text, cx),
        };
        if goal {
            return;
        }
        let Some(chat) = self.controls() else { return };
        let mut prompt = Prompt::new(text).with_selection(chat.composer_selection());
        match how {
            Submission::Send => {
                let Some(transcript) = self.transcript() else { return };
                prompt.files = self.attached.take();
                if transcript.update(cx, |t, cx| t.send_prompt_with(prompt, cx)) {
                    self.emptied_by_sending(window, cx);
                }
            }
            Submission::Queue => {
                let id = chat.id.clone();
                prompt.files = self.attached.take();
                self.emptied_by_sending(window, cx);
                self.queue_prompt(id, prompt, cx);
            }
        }
        cx.notify();
    }

    /// Empties the composer once what's in it is sent, and keeps it empty at once, so what was sent can't come back as
    /// a draft.
    pub(super) fn emptied_by_sending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        self.sent_from_composer(self.composer.text(cx), false, cx);
        self.composer.clear(window, cx);
        let prior = self.start_error.take_if(|(id, _)| Some(&*id) == self.active.as_ref());
        if let Some((_, super::FirstIssue::Unsent { next: Some(next), .. })) = prior {
            self.composer.restore_at_end(next.text, window, cx);
            self.attached = next.files;
        }
        self.keep_typed(true, cx);
    }

    fn planning(&self) -> bool {
        self.controls().is_some_and(|s| s.agent.mode.plan)
    }

    /// Only a chat has a mode, so there's none to change while the workspace's first is being made, or before the chat
    /// showing has loaded.
    fn plan(&self) -> Plan {
        match self.controls() {
            Some(s) if self.mode_planning(&s.id, true).is_some() => Plan::of(self.planning()),
            _ => Plan::Unavailable,
        }
    }

    /// `None` if it has no such mode, for a kind this build can't name, and when the hub refused to describe its
    /// agents.
    fn mode_planning(&self, chat: &ChatId, planning: bool) -> Option<(AgentKind, ApprovalMode)> {
        let agent = self
            .controls()
            .filter(|s| s.id == *chat)
            .map(|s| s.agent.selection.agent)
            .or_else(|| self.row(chat).map(|s| s.agent))?;
        let held = self.records.snapshot();
        Some((agent, held.agents().of(agent)?.mode_for(planning)?))
    }

    /// It changes once the agent has agreed. A press while the hub hasn't answered the one before undoes that one.
    fn toggle_plan_mode(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.controls().map(|s| s.id.clone()) else { return };
        let asked = self.chats.get(&chat).and_then(|chat| chat.settings.plan_asked);
        let planning = !asked.unwrap_or_else(|| self.planning());
        self.want_plan_mode(chat, planning, cx);
    }

    pub(super) fn want_plan_mode(&mut self, chat: ChatId, planning: bool, cx: &mut Context<Self>) {
        if self.held(&chat).settings.plan_asked.replace(planning).is_none() {
            self.ask_plan_mode(chat, planning, cx);
        }
    }

    /// One at a time, so the hub takes them in the order they were pressed.
    fn ask_plan_mode(&mut self, chat: ChatId, planning: bool, cx: &mut Context<Self>) {
        let Some((agent, mode)) = self.mode_planning(&chat, planning) else {
            if let Some(chat) = self.chats.get_mut(&chat) {
                chat.settings.plan_asked = None;
            }
            return;
        };
        cx.notify();
        let round = self.round;
        let changing = self.linked.send(|api: ChatControlsClient| api.set_mode(chat.clone(), agent, mode));
        cx.spawn(async move |this, cx| {
            let changed = worded("change that", changing.await);
            let _ = this.update(cx, |pane, cx| {
                if pane.round != round {
                    return;
                }
                let Some(held) = pane.chats.get_mut(&chat) else { return };
                match held.settings.planned(changed) {
                    Err(message) => cx.emit(PaneEvent::Error(message)),
                    Ok(Some(wanted)) if wanted != planning => pane.want_plan_mode(chat, wanted, cx),
                    Ok(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn selecting_model(&self) -> bool {
        self.controls().is_some_and(|controls| {
            self.chats.get(&controls.id).is_some_and(|chat| chat.settings.selecting_model(controls))
        })
    }

    /// It's centred under the transcript's column and a little wider, so the transcript's text sits inside its edges.
    /// While the agent waits on a question or a tool's use, that's asked here instead.
    pub(super) fn composer_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Settle the links shown this frame, even when the queue and composer no longer show any.
        self.composer_links.drawing(cx);
        let client_transcript::Headings { above, tray: goal } = self.goal_heading(window, cx).unwrap_or_default();
        let sections = [goal, self.steps_section(window, cx), self.queue_card(window, cx)];
        let tray = client_ui::composer_tray(sections.into_iter().flatten().collect(), window, cx);
        let column = v_flex().w_full().children(above).children(tray);
        let around = |inside: AnyElement| client_transcript::around_column(column.child(inside));
        if let Some(question) = self.transcript().and_then(|t| t.read(cx).question().cloned()) {
            return around(question.into_any_element())
                .flex_none()
                .pb(look::Space::Large)
                .pt(client_transcript::ABOVE_THE_COMPOSER);
        }
        if let Some(bar) = self.conversation_bar(window, cx) {
            return around(bar).flex_none().pb(look::Space::Large).pt(client_transcript::ABOVE_THE_COMPOSER);
        }
        let planning = self.planning();
        let (surface, border) = plan_mode::colors(planning, look::colors(cx).control_edge, cx);
        let composer = NewPrompt {
            layout: PromptLayout::Chat,
            readonly: !self.can_edit(),
            field: &self.composer,
            files: &self.attached,
            links: &self.composer_links,
            plan: self.plan(),
            toggle: Self::toggle_plan_mode,
            attach: |pane, reading, cx| pane.attach(reading, cx),
            remove: Self::remove_attached,
        };
        let root = v_flex().region(Region::Composer).w_full().border(look::EDGE).border_color(border).bg(surface);
        let root = composer.surface(root, planning, self, cx);
        let hint = self.sending_hint(cx);
        let body = composer.body(root, hint, |bar, cx| self.bar(bar, window, cx), window, cx);
        around(body.into_any_element()).flex_none().pb(look::Space::Large).pt(client_transcript::ABOVE_THE_COMPOSER)
    }

    /// The main action is twice as far from the rest as they are from each other, so it stands apart.
    fn bar(&self, bar: Div, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut picker = h_flex().flex_1().min_w_0().children(self.models_status(cx));
        if self.controls().is_some() {
            picker = picker.child(self.model_control(window, cx));
        }
        let beside = self.beside_the_main_action(window, cx);
        // Left out when there's nothing in it, so it doesn't push the main action in by a gap.
        let beside = (!beside.is_empty()).then(|| h_flex().flex_none().gap(look::Space::Small).children(beside));
        let agents = h_flex().flex_none().gap(look::Space::Large).children(beside).child(self.main_action(cx));
        bar.child(picker).child(agents).into_any_element()
    }

    /// Something new for the bar's right end goes here, and being a [`Slot`] is what lines it up and spaces it.
    fn beside_the_main_action(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Slot> {
        let usage = self.usage(cx);
        let agents = self.plug(window, cx).into_iter().chain(self.usage_bars(usage.as_ref(), window, cx));
        let agents = agents.chain(self.context_ring(usage.as_ref(), window, cx));
        let conversation = crate::conversing::offered(cx).then(|| self.conversation_button(window, cx));
        let microphone = self.microphone(window, cx);
        agents.chain(conversation).chain(microphone).collect()
    }

    pub(super) fn stop_offer(&self) -> StopOffer {
        self.controls().map_or_default(StopOffer::of)
    }

    pub(crate) fn stop_from_keyboard(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stop_offer(), StopOffer::Available | StopOffer::Retry) {
            self.stop_agent(cx);
        }
    }

    pub(super) fn work_stop(&self, id: &'static str, cx: &App) -> Option<look::Button> {
        let offer = self.stop_offer();
        if offer == StopOffer::Hidden {
            return None;
        }
        let stopping = offer == StopOffer::Pending;
        Some(look::stop_button(id, Slot::SIZE, cx).off(stopping).tooltip_with_action(
            if stopping { "Stopping" } else { "Stop" },
            &StopAgent,
            None,
        ))
    }

    fn main_action(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(stop) = self.work_stop("stop", cx) {
            stop.on_click(cx.listener(|t, _, _, cx| t.stop_agent(cx))).into_any_element()
        } else {
            look::icon_button("send", look::ButtonKind::Main, look::ControlSize::Small, IconName::ArrowUp)
                // What's typed waits for the hub, as `hub_went_away` says.
                .off(!self.ready_to_send())
                .tooltip_with_action("Send", &crate::keys::SEND, Some("Input"))
                .on_click(cx.listener(|t, _, window, cx| t.submit(Submission::Send, window, cx)))
                .into_any_element()
        }
    }
}

/// A box of one size that holds a control, so things of different sizes line up with the main action, sit the same
/// distance apart, and are as easy to point at as each other.
pub(super) struct Slot(Div);

impl Slot {
    pub(super) const SIZE: look::ControlSize = look::ControlSize::Small;

    pub(super) fn holding(holds: impl IntoElement, window: &Window) -> Self {
        Self(middle().flex_none().size(Self::SIZE.height(window)).child(holds))
    }
}

impl IntoElement for Slot {
    type Element = Div;

    fn into_element(self) -> Div {
        self.0
    }
}

pub(super) fn middle() -> Div {
    div().flex().items_center().justify_center()
}
