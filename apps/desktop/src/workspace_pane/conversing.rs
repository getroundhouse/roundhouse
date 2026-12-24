//! The composer's text field still has the keys while the bar shows, so holding Space hears what's said as dictating
//! does, into the field, and letting go sends it. Any other key typed turns the mode off and brings the composer back
//! with it typed there.

use client_core::conversation::{Conversation, HereNow, Needs, Readiness, Shows, Stage};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    AnyElement, App, Context, Focusable as _, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div, relative,
};
use look::{InRegion as _, Region, Shaped as _, Typeset as _};
use protocol::client::conversation::SessionConversationStart;
use protocol::model::SessionId;
use protocol::prompt::Prompt;

use super::composer::Slot;
use super::setting_up::{self, CONVERSATION_RETRY, CONVERSATION_TURN_ON};
use super::{PaneEvent, WorkspacePane};
use crate::{ConversationMode, StopAgent};

const BAR_CORNER: look::Corner = look::Corner::Card;

pub const CONVERSATION_MODE: &str = "conversation-mode";
pub const CONVERSATION_TYPE: &str = "conversation-type";
pub const CONVERSATION_STOP: &str = "conversation-stop";
pub const TAKE_OVER: &str = "conversation-take-over";
pub const CONVERSATION_BAR: &str = Region::ConversationBar.id();

/// A chat being talked to, from the start of dictation until what was said has settled.
pub(super) struct Talking {
    chat: SessionId,
    /// What the composer held as talking began, which isn't part of what they say, and is put back once it's sent.
    before: String,
    /// What was typed since, which waits to go in until what's said has, so it isn't said too.
    typed: String,
}

impl WorkspacePane {
    fn conversation_here<'a>(&self, cx: &'a App) -> Option<&'a Conversation> {
        self.conversation_of(self.active.as_ref()?, cx).filter(|conversation| conversation.is_here())
    }

    fn conversation_of<'a>(&self, session: &SessionId, cx: &'a App) -> Option<&'a Conversation> {
        self.conversations.read(cx).get(session)
    }

    /// Until dictation and speech are ready here, the card that sets them up opens instead, and starts the mode once
    /// they are.
    pub fn start_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active.clone() else { return };
        if !crate::conversing::needs(cx).ready() {
            self.set_up(cx);
            return;
        }
        window.focus(&self.composer.input.focus_handle(cx), cx);
        let asking = self.linked.ask(SessionConversationStart { id });
        cx.spawn(async move |this, cx| {
            if let Err(e) = asking.recv().await {
                let couldnt = client_core::refusals::couldnt("turn conversation mode on", &e);
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(couldnt)));
            }
        })
        .detach();
    }

    /// Turns conversation mode off once the voice has stopped and the hub has been told how far it got. If the hub
    /// refuses, the mode is still on, and the app says why.
    fn end_conversation(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.active.clone() else { return };
        let Some(ending) = self.conversations.update(cx, |conversations, _| conversations.end(&id)) else { return };
        cx.spawn(async move |this, cx| {
            let Err(e) = ending.recv().await else { return };
            let _ = this.update(cx, |t, cx| {
                if let (Some(session), Some(voices)) =
                    (t.shown.session(&id).cloned(), crate::conversing::voices(cx).cloned())
                {
                    t.conversations.update(cx, |conversations, _| conversations.refused(&session, &voices));
                }
                cx.emit(PaneEvent::Error(client_core::refusals::couldnt("turn conversation mode off", &e)));
            });
        })
        .detach();
    }

    pub fn conversation_is_here(&self, cx: &App) -> bool {
        self.conversation_here(cx).is_some()
    }

    /// What the composer held as dictation began isn't part of what they say.
    pub(super) fn start_talking(&mut self, cx: &mut Context<Self>) {
        if self.dictation_chat != self.active || self.conversation_here(cx).is_none() {
            return;
        }
        let Some(chat) = self.active.clone() else { return };
        self.conversations.update(cx, |conversations, _| conversations.talk(&chat));
        self.talking = Some(Talking { chat, before: self.composer.text(cx), typed: String::new() });
    }

    /// Puts back what the composer held before, and then what was typed meanwhile. Returns whether it was said in
    /// conversation mode, rather than dictated.
    pub(super) fn send_said(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Another chat shows now, whose composer holds its own words: nothing of them was said.
        if self.talking.as_ref().is_some_and(|talking| self.active.as_ref() != Some(&talking.chat)) {
            self.let_go_unsaid(cx);
            return false;
        }
        let Some(Talking { chat, before, typed }) = self.talking.take() else { return false };
        let now = self.composer.text(cx);
        let said = said_since(&before, &now).trim().to_string();
        let transcript = self.transcript().filter(|_| !said.is_empty());
        let sent = transcript.zip(self.session()).is_some_and(|(t, session)| {
            let prompt = Prompt::new(said.clone()).said_out_loud().with_composer(session);
            t.update(cx, |t, cx| t.send_prompt_with(prompt, cx))
        });
        // After it's sent, so an end asked for meanwhile comes after it.
        self.conversations.update(cx, |conversations, _| conversations.let_go(&chat, sent));
        if sent {
            self.sent_from_composer(said, true, cx);
            self.composer.restore(before, 0, window, cx);
            self.keep_typed(true, cx);
        }
        if !typed.is_empty() {
            self.composer.input.update(cx, |composer, cx| composer.insert(typed, window, cx));
        }
        true
    }

    /// Lets go of the chat being talked to with nothing sent, so an end asked for meanwhile goes to the hub and the
    /// voice reads again.
    pub(super) fn let_go_unsaid(&mut self, cx: &mut App) {
        let Some(Talking { chat, .. }) = self.talking.take() else { return };
        self.conversations.update(cx, |conversations, _| conversations.let_go(&chat, false));
    }

    pub(super) fn conversation_button(&self, window: &Window, cx: &mut Context<Self>) -> Slot {
        let button = look::icon_button(CONVERSATION_MODE, look::ButtonKind::Borderless, Slot::SIZE, Lucide::AudioLines)
            .accessibility_label("Conversation mode")
            .tooltip_with_action("Conversation mode", &ConversationMode, None)
            .on_click(cx.listener(|t, _, window, cx| t.start_conversation(window, cx)));
        Slot::holding(self.with_setup_card(button, cx), window)
    }

    pub(super) fn conversation_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?.clone();
        let tail = self.transcript()?.read(cx).log().tail().clone();
        let field = self.composer.dictation.read(cx);
        let hearing = field.is_dictating() && self.dictation_chat == self.active;
        let needs = crate::conversing::needs(cx);
        let conversation = self.conversation_of(self.active.as_ref()?, cx)?;
        let here = HereNow { hearing, reading: conversation.reading_a_reply(), needs };
        let shows = conversation.shows(&session, &tail, &here);
        let words = shows.says().map(|words| says(words, cx));
        Some(match shows {
            Shows::Composer => return None,
            Shows::Here { stage, needs } => self.bar_here(&stage, &needs, words, window, cx),
            Shows::Elsewhere { .. } => {
                let mut actions: Vec<AnyElement> = shows
                    .on()
                    .map(|on| div().text_color(look::colors(cx).text_faint).child(on).into_any_element())
                    .into_iter()
                    .collect();
                actions.extend(self.take_over("Take over", cx));
                bar(Lucide::AudioLines, words?, actions, window, cx).into_any_element()
            }
            Shows::MovedTo { .. } => {
                let take_back = self.take_over("Take back", cx).into_iter().collect();
                bar(Lucide::AudioLines, words?, take_back, window, cx).into_any_element()
            }
        })
    }

    /// `words` are what it says, where every client says the same.
    fn bar_here(
        &self,
        stage: &Stage,
        needs: &Needs,
        words: Option<AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = look::colors(cx);
        let type_ = look::button(CONVERSATION_TYPE, look::ButtonKind::Borderless, look::ControlSize::Small, "Type")
            .icon(Icon::new(Lucide::Keyboard))
            .tooltip("Leave conversation mode to type")
            .on_click(cx.listener(|t, _, window, cx| t.leave_to_type(None, window, cx)))
            .into_any_element();
        // How to talk on a Mac, where the bar says nothing more.
        let says = words.unwrap_or_else(|| {
            h_flex()
                .gap(look::Space::Small)
                .child("Hold")
                .child(look::key(look::KeyKind::Capped, "space"))
                .child("to talk")
                .into_any_element()
        });
        let (icon, says, actions) = match stage {
            Stage::Hearing => self.hearing(window, cx),
            Stage::Speaking => {
                let says = h_flex()
                    .gap(look::Space::Small)
                    .child(says)
                    .child(div().text_color(colors.text_faint).child("· hold Space to talk over it"));
                let stop = super::composer::stop_button(CONVERSATION_STOP, cx)
                    .accessibility_label("Stop speaking")
                    .tooltip("Stop speaking, or Esc")
                    .on_click(cx.listener(|t, _, _, cx| t.stop_voice(cx)))
                    .into_any_element();
                (Lucide::AudioLines, says.into_any_element(), vec![type_, stop])
            }
            Stage::Working { .. } => {
                let stop = super::composer::stop_button(CONVERSATION_STOP, cx)
                    .accessibility_label("Stop the agent")
                    .tooltip_with_action("Stop", &StopAgent, None)
                    .on_click(cx.listener(|t, _, _, cx| {
                        t.stop_voice(cx);
                        t.stop_agent(cx);
                    }))
                    .into_any_element();
                (Lucide::AudioLines, says, vec![type_, stop])
            }
            Stage::Waiting => Self::waiting(needs, says, type_),
        };
        let surface = bar(icon, says, actions, window, cx);
        // Space types nothing here, so it's held for less before it talks than where it types.
        let surface =
            if needs.ready() { dictation_ui::Field::keys_to_talk(surface, &self.composer.dictation) } else { surface };
        let surface = surface
            .track_focus(&self.composer.input.focus_handle(cx))
            .capture_key_down(cx.listener(Self::key_in_the_bar))
            .child(self.composer.dictation.read(cx).edge(BAR_CORNER));
        surface.into_any_element()
    }

    fn hearing(&self, window: &Window, cx: &mut Context<Self>) -> (Lucide, AnyElement, Vec<AnyElement>) {
        let field = self.composer.dictation.read(cx);
        let now = self.composer.text(cx);
        let before = self.talking.as_ref().map_or("", |talking| talking.before.as_str());
        let heard = said_since(before, &now).trim().to_string();
        // Once it's longer than the bar it loses its start, so the words being said now stay in view.
        let words = h_flex()
            .w_full()
            .min_w_0()
            .gap(look::Space::Small)
            .child(from_the_end(div().flex_initial()).child(heard))
            .children(field.live_line(window, cx).map(|live| from_the_end(live.flex_none().max_w(relative(1.0)))));
        let let_go = div().text_color(look::colors(cx).text_faint).child("Let go to send").into_any_element();
        let esc = look::button(CONVERSATION_STOP, look::ButtonKind::Borderless, look::ControlSize::Small, "Esc")
            .accessibility_label("Drop what was said")
            .on_click(cx.listener(|t, _, window, cx| t.drop_said(window, cx)))
            .into_any_element();
        (Lucide::AudioLines, words.into_any_element(), vec![let_go, esc])
    }

    fn waiting(needs: &Needs, says: AnyElement, type_: AnyElement) -> (Lucide, AnyElement, Vec<AnyElement>) {
        if let Some(part) = needs.failed() {
            let retry =
                look::button(CONVERSATION_RETRY, look::ButtonKind::Borderless, look::ControlSize::Small, "Retry")
                    .on_click(move |_, _, cx| setting_up::retry(part, cx))
                    .into_any_element();
            return (Lucide::TriangleAlert, says, vec![retry, type_]);
        }
        if needs.turn_on().is_some() {
            let not_on = needs.not_on();
            let turn_on =
                look::button(CONVERSATION_TURN_ON, look::ButtonKind::Borderless, look::ControlSize::Small, "Turn on")
                    .on_click(move |_, _, cx| setting_up::turn_on(&not_on, cx))
                    .into_any_element();
            return (Lucide::AudioLines, says, vec![turn_on, type_]);
        }
        let getting_ready =
            [&needs.dictation, &needs.speech].into_iter().any(|readiness| *readiness != Readiness::Ready);
        (if getting_ready { Lucide::Download } else { Lucide::AudioLines }, says, vec![type_])
    }

    /// `None` where conversation mode can't be on this device, so it can't come here.
    fn take_over(&self, label: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::conversing::converses_here(cx) {
            return None;
        }
        let button = look::button(TAKE_OVER, look::ButtonKind::Borderless, look::ControlSize::Small, label)
            .on_click(cx.listener(|t, _, window, cx| t.start_conversation(window, cx)));
        Some(self.with_setup_card(button, cx))
    }

    fn key_in_the_bar(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key == "space" && !keystroke.modifiers.modified() {
            return;
        }
        if keystroke.key == "escape" && self.conversation_here(cx).is_some_and(Conversation::reading) {
            self.stop_voice(cx);
            cx.stop_propagation();
            return;
        }
        let typed =
            keystroke.key_char.as_ref().filter(|_| !keystroke.modifiers.control && !keystroke.modifiers.platform);
        if let Some(typed) = typed.cloned() {
            self.leave_to_type(Some(typed.into()), window, cx);
            cx.stop_propagation();
        }
    }

    fn leave_to_type(&mut self, typed: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.end_conversation(cx);
        window.focus(&self.composer.input.focus_handle(cx), cx);
        let Some(typed) = typed else { return };
        match self.talking.as_mut().filter(|talking| self.active.as_ref() == Some(&talking.chat)) {
            Some(talking) => talking.typed.push_str(&typed),
            None => self.composer.input.update(cx, |composer, cx| composer.insert(typed, window, cx)),
        }
    }

    fn stop_voice(&mut self, cx: &mut Context<Self>) {
        if let Some(conversation) = self.conversation_here(cx) {
            conversation.stop_voice();
        }
        cx.notify();
    }

    fn drop_said(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.dictation.update(cx, |field, cx| field.cancel(window, cx));
    }
}

/// Wherever the composer's cursor put it.
fn said_since<'a>(before: &str, now: &'a str) -> &'a str {
    let same =
        |a: &mut dyn Iterator<Item = (char, char)>| a.take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
    let start: usize = same(&mut before.chars().zip(now.chars()));
    let room = before.len().min(now.len()) - start;
    let end: usize = same(&mut before.chars().rev().zip(now.chars().rev())).min(room);
    &now[start..now.len() - end]
}

fn says(words: String, cx: &Context<WorkspacePane>) -> AnyElement {
    div().text_color(look::colors(cx).text).truncate().child(words).into_any_element()
}

fn from_the_end<E: Styled>(words: E) -> E {
    words.min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_start()
}

fn bar(
    icon: Lucide,
    says: AnyElement,
    actions: Vec<AnyElement>,
    window: &Window,
    cx: &Context<WorkspacePane>,
) -> impl IntoElement + InteractiveElement + ParentElement {
    let colors = look::colors(cx);
    h_flex()
        .region(Region::ConversationBar)
        .role(Role::Group)
        .aria_label("Conversation mode")
        .relative()
        .w_full()
        .gap(look::Space::Medium)
        .px(look::Space::Large)
        .py(look::Space::Medium)
        .corners(BAR_CORNER)
        .border(look::EDGE)
        .border_color(colors.control_edge)
        .bg(colors.inset)
        .typeset(look::Type::Body, window)
        .child(Icon::new(icon).text_color(colors.text_muted))
        .child(div().flex_1().min_w_0().child(says))
        .child(h_flex().flex_none().gap(look::Space::Small).children(actions))
}

#[cfg(test)]
mod tests {
    use super::said_since;

    #[test]
    fn what_was_said_is_only_what_went_in() {
        assert_eq!(said_since("", "what's the status"), "what's the status");
        assert_eq!(said_since("draft", "draft what's the status"), " what's the status");
        assert_eq!(said_since("a draft", "a what's the status draft"), "what's the status ");
        assert_eq!(said_since("aa", "aaa"), "a");
        assert_eq!(said_since("café", "café olé"), " olé");
        assert_eq!(said_since("draft", "draft"), "");
    }
}
