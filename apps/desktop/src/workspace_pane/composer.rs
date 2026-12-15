use client_ui::references::prompt_links;
use client_ui::{Picked, model_picker, plan_mode};
use gpui_kit::component::input::{InputEditsEvent, InputEvent, Textarea, TextareaState};
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, Focusable as _, IntoElement, ParentElement, Styled,
    Subscription, Window, div, px,
};
use look::{InRegion as _, Region};
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::client::sessions::SessionConfigure;
use protocol::model::SessionId;
use protocol::prompt::Prompt;

use super::dictating::Then;
use super::{PaneEvent, WorkspacePane};
use crate::composing::{self, Plan};
use crate::{StopAgent, attached, prompt_cache};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hub {
    Here,
    /// The app is connecting to one again, with the pane still on screen.
    Away,
}

/// While the agent works, Enter steers it, and Cmd-Enter queues what's typed for after it finishes.
pub(super) fn new_input(
    window: &mut Window,
    cx: &mut Context<WorkspacePane>,
) -> (Entity<TextareaState>, [Subscription; 2]) {
    let input = cx.new(|cx| {
        TextareaState::new(window, cx)
            // Room for a paragraph before it grows, so a longer prompt doesn't start out cramped.
            .auto_grow(1, 12)
            .submit_on_enter(true)
            .placeholder("Ask the agent to do something")
    });
    let on_edits = cx.subscribe(&input, |_, input, event: &InputEditsEvent, cx| {
        input.update(cx, |input, cx| prompt_links::edited(input, event, cx));
    });
    let on_enter = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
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
    });
    (input, [on_edits, on_enter])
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
        if self.once_dictated(Then::Send, cx) {
            return;
        }
        if self.hub == Hub::Away {
            return;
        }
        let text = self.composer.read(cx).text().to_string();
        if self.submit_goal(&text, window, cx) {
            return;
        }
        let Some(transcript) = self.transcript() else { return };
        let files = self.attached.take();
        // A prompt that fails comes back as a draft.
        if transcript.update(cx, |t, cx| t.send_prompt_with(Prompt::carrying(text, files), cx)) {
            self.emptied_by_sending(window, cx);
        }
        cx.notify();
    }

    /// Replacing the whole draft emits no edit. Restore its links together with its text and caret.
    pub(super) fn set_composer(&self, caret: usize, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |input, cx| {
            input.set_value(prompt_links::draft(text), window, cx);
            input.set_selected_range(caret..caret, cx);
        });
    }

    /// Empties the composer once what's in it is sent, and keeps it empty at once, so what was sent can't come back as
    /// a draft.
    pub(super) fn emptied_by_sending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        self.sent_from_composer(self.composer.read(cx).text().to_string(), false, cx);
        self.composer.update(cx, |c, cx| c.set_value("", window, cx));
        self.keep_typed(true, cx);
    }

    /// The hub only agrees once a running agent has, so the picker changes when this comes back.
    pub fn configure(&mut self, change: Settings, cx: &mut Context<Self>) {
        let Some(id) = self.active.clone() else { return };
        self.configure_chat(id, change, cx, |_, _, _| {});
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

    fn picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (now_ms, agent) = (look::now_ms(cx), self.picker_agent());
        let model_and_effort = self
            .session()
            .map(|s| (s.model.clone(), s.effort.clone(), prompt_cache::switching_note(self.shown.all(), s, now_ms)));
        let this = cx.weak_entity();
        let models = move |picked: Picked, _: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |t, cx| {
                let Some(effort) = t.session().map(|s| s.effort.clone()) else { return };
                t.configure(picked.change(t.picker_agent().as_ref(), &effort), cx);
            });
        };
        h_flex()
            .flex_1()
            .min_w_0()
            // Only a chat has a model, so there's none to show while the workspace's first is being made.
            .children(self.models_status(cx))
            .when_some(model_and_effort.filter(|_| !self.models_waiting()), |row, (model, effort, switching)| {
                row.child(model_picker("model-picker", agent.as_ref(), &model, effort, switching, models))
            })
    }

    /// It's centred under the transcript's column and a little wider, so the transcript's text sits inside its edges.
    /// While the agent waits on a question or a tool's use, that's asked here instead.
    pub(super) fn composer_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Settle the links shown this frame, even when the queue and composer no longer show any.
        self.composer_references.drawing(cx);
        let goal = self.goal_heading(window, cx);
        let tray = self.composer_tray(window, cx);
        let around = |inside: AnyElement| {
            transcript::around_column(v_flex().w_full().children(goal).children(tray).child(inside))
        };
        if let Some(question) = self.transcript().and_then(|t| t.read(cx).question().cloned()) {
            return around(question.into_any_element())
                .flex_none()
                .pb(look::Space::Large)
                .pt(transcript::ABOVE_THE_COMPOSER);
        }
        if let Some(bar) = self.conversation_bar(window, cx) {
            return around(bar).flex_none().pb(look::Space::Large).pt(transcript::ABOVE_THE_COMPOSER);
        }
        let planning = self.planning();
        let attached = self.attached_tiles(window, cx);
        let bar = self.bar(window, cx).into_any_element();
        let (surface, border) = plan_mode::colors(planning, look::colors(cx).control_edge, cx);
        let this = cx.weak_entity();
        let textarea = Textarea::new(&self.composer)
            .on_paste(move |item, _, cx| this.update(cx, |t, cx| t.paste(item, cx)).unwrap_or(false));
        let textarea = textarea.when(!self.composer.read(cx).tokens().is_empty(), |field| {
            self.composer_references.with_chips(field, window, cx)
        });
        let composer = v_flex().region(Region::Composer).w_full().border(look::EDGE).border_color(border).bg(surface);
        let composer = composing::place(composer, planning, look::Corner::Card, cx, Self::toggle_plan_mode);
        let composer = attached::takes_drops(composer, cx, |t: &mut Self, paths, cx| t.attach_paths(paths, cx))
            .children(attached)
            // Keep the usual four-line writing area, shared with tentative words.
            .child(composing::writing_area(&self.composer, textarea, &self.dictation, window, cx).min_h(px(104.0)))
            .child(bar)
            .child(self.dictation.read(cx).edge());
        around(composer.into_any_element()).flex_none().pb(look::Space::Large).pt(transcript::ABOVE_THE_COMPOSER)
    }

    /// The main action is twice as far from the rest as they are from each other, so it stands apart.
    fn bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let bar = h_flex()
            .w_full()
            .px(look::Space::Medium)
            .pt(look::Space::Small)
            .pb(look::Space::Medium)
            .gap(look::Space::Small);
        if let Some(controls) = dictation_ui::Field::controls(&self.dictation, look::ControlSize::Small, window, cx) {
            return bar.child(controls).into_any_element();
        }
        let field = self.composer.focus_handle(cx);
        let add =
            composing::plus_menu("add", self.plan(), field, cx, |t: &mut Self, paths, cx| t.attach_paths(paths, cx));
        let picker = self.picker(cx).into_any_element();
        let beside = self.beside_the_main_action(window, cx);
        // Left out when there's nothing in it, so it doesn't push the main action in by a gap.
        let beside = (!beside.is_empty()).then(|| h_flex().flex_none().gap(look::Space::Small).children(beside));
        let agents = h_flex().flex_none().gap(look::Space::Large).children(beside).child(self.main_action(cx));
        bar.child(add).child(picker).child(agents).into_any_element()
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
                .off(self.hub == Hub::Away)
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
