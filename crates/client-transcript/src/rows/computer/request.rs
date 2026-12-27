//! The card that asks a person before an agent runs a command. It names the computer only to someone
//! reading it on another one.

use std::fmt::Write as _;
use std::rc::Rc;

use client_ui::{Response, TranscriptCard};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, ElementId, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, Reach, Shaped as _, Side, Space, Type, Typeset as _};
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

pub(crate) enum Press {
    Answer(Answer),
    /// Opens or closes the details.
    Details,
}

pub(super) type OnPress = Rc<dyn Fn(Press, &mut App)>;

/// Who asked, and where from.
pub(crate) struct Context {
    /// Tells one card's buttons from another's.
    pub(crate) key: u64,
    pub(crate) agent: SharedString,
    /// In the agent's words.
    pub(crate) reason: SharedString,
    pub(crate) hub: SharedString,
    pub(crate) prompt_from: Option<SharedString>,
    pub(crate) details: bool,
    /// An answer is on its way to the hub.
    pub(crate) answering: bool,
    pub(crate) press: OnPress,
}

pub(crate) struct CommandRequest {
    pub(crate) context: Context,
    pub(crate) on: Destination,
    /// The whole command, exactly as it will run.
    pub(crate) command: AnyElement,
    pub(crate) folder: SharedString,
}

impl CommandRequest {
    pub(crate) fn draw(self, window: &Window, cx: &App) -> TranscriptCard {
        let Self { context, on, command, folder } = self;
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
        let input = v_flex()
            .gap(Space::Small)
            .child(code)
            .child(context.effect(effect, window, cx))
            .children(context.details.then(|| context.details(access.clone(), window, cx)));
        let chat = match Reach::of(window) {
            Reach::Desk => "Allow for this chat",
            Reach::Handheld => "Allow for chat",
        };
        let chat = context.answer("allow-chat", ButtonKind::Edged, chat, Answer::CommandsForChat).tooltip(access);
        let once = context.answer("run", ButtonKind::Main, "Run once", Answer::RunOnce);
        TranscriptCard {
            icon: IconName::Terminal,
            title: format!("Run on {}?", on.asked()).into(),
            body: input,
            response: Response::Waiting(context.answers(chat, once)),
        }
    }
}

impl Context {
    fn button(&self, name: &'static str) -> ElementId {
        ElementId::NamedInteger(name.into(), self.key)
    }

    fn answer(&self, name: &'static str, kind: ButtonKind, words: &'static str, answer: Answer) -> look::Button {
        let press = self.press.clone();
        look::button(self.button(name), kind, ControlSize::Regular, words)
            .off(self.answering)
            .on_click(move |_, _, cx| press(Press::Answer(answer), cx))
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

    /// What allowing it does, with the button that opens the details.
    fn effect(&self, effect: String, window: &Window, cx: &App) -> Div {
        let press = self.press.clone();
        let id = self.button("request-info");
        let info = look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, IconName::Info)
            .accessibility_label("Command details")
            .tooltip("Command details")
            .on_click(move |_, _, cx| press(Press::Details, cx))
            .stands_out(&[Side::Right, Side::Top, Side::Bottom]);
        h_flex().gap(Space::Small).child(note(effect, window, cx).flex_1().min_w_0()).child(info)
    }

    fn details(&self, access: String, window: &Window, cx: &App) -> Div {
        let mut from = format!("{} hub", self.hub);
        if let Some(device) = &self.prompt_from {
            let _ = write!(from, "  ·  Prompt from {device}");
        }
        v_flex()
            .pt(Space::Small)
            .gap(Space::XSmall)
            .child(div().child(self.reason.clone()))
            .child(note(from, window, cx))
            .child(note(access, window, cx))
    }
}

fn note(text: String, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text)
}
