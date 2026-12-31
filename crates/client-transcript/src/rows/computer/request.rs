//! The card that asks a person before an agent runs a command. It names the computer only to someone
//! reading it on another one.

use std::rc::Rc;

use client_ui::{Response, TranscriptCard};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Reach, Shaped as _, Space, Type, Typeset as _};
use protocol::computer::Answer;

/// The computer a request is for, as the person reading it knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    /// The one they're reading it on, which others call this.
    Here(SharedString),
    Remote(SharedString),
}

impl Destination {
    fn asked(&self) -> String {
        match self {
            Self::Here(_) => "this computer".into(),
            // The name stays on one line.
            Self::Remote(name) => format!("a remote computer ({})", name.replace(' ', "\u{a0}")),
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Here(name) | Self::Remote(name) => name,
        }
    }
}

type OnAnswer = Rc<dyn Fn(Answer, &mut App)>;

pub(crate) struct Context {
    /// Tells one card's buttons from another's.
    pub(crate) key: u64,
    pub(crate) agent: SharedString,
    /// An answer is on its way to the hub.
    pub(crate) answering: bool,
    pub(crate) on_answer: OnAnswer,
}

pub(crate) struct CommandRequest {
    pub(crate) context: Context,
    pub(crate) on: Destination,
    /// In the agent’s words.
    pub(crate) reason: Option<SharedString>,
    /// The whole command, exactly as it will run.
    pub(crate) command: AnyElement,
    pub(crate) folder: SharedString,
}

impl CommandRequest {
    pub(crate) fn draw(self, window: &Window, cx: &App) -> TranscriptCard {
        let Self { context, on, reason, command, folder } = self;
        let code = div()
            .typeset_code(window, cx)
            .bg(look::colors(cx).pane)
            .corners(look::Corner::Control)
            .px(Space::Medium)
            .py(Space::Small)
            .child(command);
        let effect = format!("Runs as you in {folder}. Output goes to {} and this chat.", context.agent);
        let access = format!(
            "Chat access lets {} run any command on {} until you revoke access or close this chat.",
            context.agent,
            on.name()
        );
        let effect = div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(effect);
        let reason = reason.map(|words| {
            div().id("command-reason").role(Role::Label).aria_label(words.clone()).child(words).test_support()
        });
        let body =
            v_flex().gap(Space::Medium).children(reason).child(v_flex().gap(Space::Small).child(code).child(effect));
        let chat = match Reach::of(window) {
            Reach::Desk => "Allow all in this chat",
            Reach::Handheld => "Allow all in chat",
        };
        let chat = context.answer("allow-chat", ButtonKind::Edged, chat, Answer::CommandsForChat).tooltip(access);
        let once = context.answer("run", ButtonKind::Main, "Run once", Answer::RunOnce);
        TranscriptCard {
            icon: IconName::Terminal,
            title: format!("Run on {}?", on.asked()).into(),
            body,
            response: Response::Waiting(context.answers(chat, once)),
        }
    }
}

impl Context {
    fn answer(&self, name: &'static str, kind: ButtonKind, words: &'static str, answer: Answer) -> look::Button {
        let on_answer = self.on_answer.clone();
        let id = ElementId::NamedInteger(name.into(), self.key);
        look::button(id, kind, ControlSize::Regular, words)
            .off(self.answering)
            .on_click(move |_, _, cx| on_answer(answer, cx))
    }

    /// The narrower permission is the main one, at the end.
    fn answers(&self, broader: look::Button, narrower: look::Button) -> Div {
        h_flex()
            .gap(Space::Small)
            .justify_between()
            .flex_wrap()
            .child(self.answer("deny", ButtonKind::Edged, "Deny", Answer::Deny))
            .child(h_flex().gap(Space::Small).child(broader).child(narrower))
    }

    pub(crate) fn only_deny(&self) -> Div {
        h_flex().child(self.answer("deny", ButtonKind::Edged, "Deny", Answer::Deny))
    }
}
