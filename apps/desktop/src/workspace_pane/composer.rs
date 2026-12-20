use client_ui::{AgentPicker, ChatChoice, MessageEditor, MessageOptions, plan_mode};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Context, Div, IntoElement, ParentElement, Styled, Window, div};
use look::{InRegion as _, Region};
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::client::sessions::{SessionConfigure, SessionSelect};
use protocol::model::SessionId;
use protocol::prompt::Prompt;

use super::dictating::Then;
use super::{PaneEvent, WorkspacePane};
use crate::composing::{Composer, Layout, Plan};
use crate::{StopAgent, prompt_cache};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hub {
    Here,
    /// The app is connecting to one again, with the pane still on screen.
    Away,
}

/// While the agent works, Enter steers it, and Cmd-Enter queues what's typed for after it finishes.
pub(super) fn new_input(window: &mut Window, cx: &mut Context<WorkspacePane>) -> MessageEditor {
    let changed =
        |this: &mut WorkspacePane, _: &_, event: &InputEvent, window: &mut Window, cx: &mut Context<WorkspacePane>| {
            match event {
                InputEvent::PressEnter { shift: false, secondary } => {
                    if *secondary && this.session().is_some_and(|s| s.status.is_active()) {
                        this.queue_typed(window, cx);
                    } else {
                        this.submit(window, cx);
                    }
                }
                InputEvent::Change => {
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
    MessageEditor::new(options, WorkspacePane::composer_about, WorkspacePane::dictation_event, changed, window, cx)
}

impl WorkspacePane {
    /// Until a new connection has caught up, nothing typed is sent: the hub may be one that's being stopped, which
    /// would take a prompt and then cut its agent off.
    pub fn hub_went_away(&mut self, cx: &mut Context<Self>) {
        self.hub = Hub::Away;
        cx.notify();
    }

    /// Sends what's typed. While something's being dictated, it sends once the last of it has gone in.
    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub == Hub::Away || self.selecting_model() {
            return;
        }
        if self.once_dictated(Then::Send, cx) {
            return;
        }
        let text = self.composer.text(cx);
        if self.submit_goal(&text, window, cx) {
            return;
        }
        let Some((transcript, session)) = self.transcript().zip(self.session()) else { return };
        let mut prompt = Prompt::new(text).with_composer(session);
        prompt.files = self.attached.take();
        // A prompt that fails comes back as a draft.
        if transcript.update(cx, |t, cx| t.send_prompt_with(prompt, cx)) {
            self.emptied_by_sending(window, cx);
        }
        cx.notify();
    }

    /// Empties the composer once what's in it is sent, and keeps it empty at once, so what was sent can't come back as
    /// a draft.
    pub(super) fn emptied_by_sending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        self.sent_from_composer(self.composer.text(cx), false, cx);
        self.composer.clear(window, cx);
        self.keep_typed(true, cx);
    }

    /// The picker follows the chat record shared with other devices.
    pub fn configure(&mut self, change: Settings, cx: &mut Context<Self>) {
        let Some(chat) = self.session() else { return };
        self.choose(SessionSelect::picking(chat, change), cx);
    }

    fn configure_chat(
        &mut self,
        id: SessionId,
        change: Settings,
        cx: &mut Context<Self>,
        answered: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        let changing = self.linked.ask(SessionConfigure { id, settings: change });
        cx.spawn(async move |this, cx| {
            let changed = changing.recv().await;
            let _ = this.update(cx, |t, cx| {
                let accepted = changed.is_ok();
                if let Err(e) = changed {
                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt("change that", &e)));
                }
                answered(t, accepted, cx);
            });
        })
        .detach();
    }

    fn planning(&self) -> bool {
        self.session().is_some_and(|s| s.mode.plan)
    }

    /// Only a chat has a mode, so there's none to change while the workspace's first is being made, or before the chat
    /// showing has loaded.
    fn plan(&self) -> Plan {
        match self.session() {
            Some(s) if self.mode_planning(&s.id, true).is_some() => Plan::of(self.planning()),
            _ => Plan::Unavailable,
        }
    }

    /// `None` if it has no such mode, for a kind this build can't name, and when the hub refused to describe its
    /// agents.
    fn mode_planning(&self, session: &SessionId, planning: bool) -> Option<ApprovalMode> {
        let agent = self.sessions().iter().find(|s| s.id == *session)?.agent;
        let held = self.records.snapshot();
        held.agents().of(agent)?.mode_for(planning)
    }

    /// It changes once the agent has agreed. A press while the hub hasn't answered the one before undoes that one.
    fn toggle_plan_mode(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session().map(|s| s.id.clone()) else { return };
        let asked = self.chats.get(&session).and_then(|chat| chat.plan_asked);
        let planning = !asked.unwrap_or_else(|| self.planning());
        self.want_plan_mode(session, planning, cx);
    }

    pub(super) fn want_plan_mode(&mut self, session: SessionId, planning: bool, cx: &mut Context<Self>) {
        if self.held(&session).plan_asked.replace(planning).is_none() {
            self.ask_plan_mode(session, planning, cx);
        }
    }

    /// One at a time, so the hub takes them in the order they were pressed.
    fn ask_plan_mode(&mut self, session: SessionId, planning: bool, cx: &mut Context<Self>) {
        let Some(mode) = self.mode_planning(&session, planning) else {
            if let Some(chat) = self.chats.get_mut(&session) {
                chat.plan_asked = None;
            }
            return;
        };
        let change = Settings { mode: Some(mode), ..Settings::default() };
        self.configure_chat(session.clone(), change, cx, move |t, accepted, cx| {
            // An earlier mode report can reach the hub after the agent accepts this request, so the returned
            // record can still show the earlier mode. Only a press since this request can supersede it.
            match (accepted, t.chats.get(&session).and_then(|chat| chat.plan_asked)) {
                (true, Some(wanted)) if planning != wanted => {
                    t.ask_plan_mode(session, wanted, cx);
                }
                _ => {
                    if let Some(chat) = t.chats.get_mut(&session) {
                        chat.plan_asked = None;
                    }
                }
            }
        });
    }

    pub(super) fn selecting_model(&self) -> bool {
        self.active.as_ref().and_then(|id| self.chats.get(id)).is_some_and(|chat| chat.selecting_model)
    }

    fn choose(&mut self, asked: SessionSelect, cx: &mut Context<Self>) {
        let id = asked.id.clone();
        self.held(&id).selecting_model = true;
        cx.notify();
        let switching = self.linked.ask(asked);
        cx.spawn(async move |this, cx| {
            let changed = switching.recv().await;
            let _ = this.update(cx, |t, cx| {
                if let Some(chat) = t.chats.get_mut(&id) {
                    chat.selecting_model = false;
                }
                if let Err(e) = changed {
                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt("change that", &e)));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let row = h_flex().flex_1().min_w_0().children(self.models_status(cx));
        let Some(s) = self.session() else { return row };
        let note = prompt_cache::switching_note(self.shown.all(), s, look::now_ms(cx));
        let selected = s.composer_selection();
        let records = self.records.snapshot();
        let Some(agent) = records.agents().of(selected.agent) else {
            return row.child(AgentPicker::unavailable("model-picker", &selected.model, &selected.effort, cx));
        };
        let models = self.picker_models();
        let (id, shown) = (s.id.clone(), selected.clone());
        let this = cx.weak_entity();
        let on_choice = move |choice: ChatChoice, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |t, cx| {
                let Some(current) = t.session() else { return };
                if t.selecting_model()
                    || current.id != id
                    || current.composer_selection() != shown
                    || t.hub == Hub::Away
                {
                    return;
                }
                match choice {
                    ChatChoice::Agent(to) if to != shown.agent => {
                        t.choose(
                            SessionSelect {
                                level: None,
                                speed: None,
                                id: id.clone(),
                                agent: to,
                                model: None,
                                effort: None,
                            },
                            cx,
                        );
                    }
                    ChatChoice::Agent(_) => {}
                    ChatChoice::Setting(setting) => {
                        t.configure(setting.change(t.picker_models().as_ref(), &shown.effort), cx);
                    }
                }
            });
        };
        let agents: Vec<_> = records
            .agents()
            .named()
            .filter(|a| a.kind == s.agent || a.capabilities.conversation.handoff.is_some())
            .cloned()
            .collect();
        let picker = AgentPicker::new(
            "model-picker",
            &agents,
            agent.kind,
            models.as_ref(),
            &selected.model,
            &selected.effort,
            on_choice,
        )
        .availability(None, &records.agents_needing_login(look::now_ms(cx)))
        .switching_note(note);
        row.child(picker)
    }

    /// It's centred under the transcript's column and a little wider, so the transcript's text sits inside its edges.
    /// While the agent waits on a question or a tool's use, that's asked here instead.
    pub(super) fn composer_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Settle the links shown this frame, even when the queue and composer no longer show any.
        self.composer_references.links.drawing(cx);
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
        let composer = Composer {
            layout: Layout::Chat,
            field: &self.composer,
            files: &self.attached,
            links: &self.composer_references.links,
            plan: self.plan(),
            toggle: Self::toggle_plan_mode,
            attach: Self::attach,
            remove: Self::remove_attached,
        };
        let root = v_flex().region(Region::Composer).w_full().border(look::EDGE).border_color(border).bg(surface);
        let root = composer.surface(root, planning, cx);
        let body = composer.body(root, None, |bar, cx| self.bar(bar, window, cx), window, cx);
        around(body.into_any_element()).flex_none().pb(look::Space::Large).pt(client_transcript::ABOVE_THE_COMPOSER)
    }

    /// The main action is twice as far from the rest as they are from each other, so it stands apart.
    fn bar(&self, bar: Div, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let picker = self.picker(cx).into_any_element();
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

    /// Work left in the background isn't a turn, since stopping a turn doesn't reach it.
    fn main_action(&self, cx: &mut Context<Self>) -> AnyElement {
        let working = self.session().is_some_and(|s| s.status.in_turn());
        if working {
            stop_button("stop", cx)
                .tooltip_with_action("Stop", &StopAgent, None)
                .on_click(cx.listener(|t, _, _, cx| t.stop_agent(cx)))
                .into_any_element()
        } else {
            look::icon_button("send", look::ButtonKind::Main, look::ControlSize::Small, IconName::ArrowUp)
                // What's typed waits for the hub, as `hub_went_away` says.
                .off(self.hub == Hub::Away || self.selecting_model())
                .tooltip_with_action("Send", &crate::keys::SEND, Some("Input"))
                .on_click(cx.listener(|t, _, window, cx| t.submit(window, cx)))
                .into_any_element()
        }
    }
}

/// A filled square rather than an icon, which would only be outlined.
pub(super) fn stop_button(id: &'static str, cx: &App) -> look::Button {
    look::stop_button(id, Slot::SIZE, cx)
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
