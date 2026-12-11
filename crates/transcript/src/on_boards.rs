//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Div, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _,
    WeakEntity, Window, div,
};
use look::on_boards::Undecided;
use look::{LineText, Signal, Size, TaskRing, Type, Typeset as _};
use protocol::capability::approvals::{Asks as Asking, Request};
use protocol::capability::asking::{Choose, Question, QuestionOption, TypedAnswer};
use protocol::capability::calls::Call;
use protocol::event::EventBody;
use serde_json::json;

use crate::questions::{Asks, ToolUse};
use crate::rows::{
    bubble, clipped, denied_line, failed_line, in_the_background, narrowed, prompt_row, working_line_of,
};
use crate::{QuestionPanel, call_line};

/// A call's line and the lines under it, which take their text from the chat they're in.
fn in_a_chat(window: &Window) -> Div {
    v_flex().typeset(Type::Body, window)
}

/// The question that lets an agent use `app`, asked in the panel a tool's use is asked in, with computer use's three
/// answers.
pub fn allow_app(app: &'static str) -> Undecided {
    Undecided::new(move |_, cx| {
        let call = Call::Mcp { server: "computer".into(), tool: "open_app".into(), input: json!({ "app": app }) };
        let request = Request { asks: Asking::Call { call }, suggested: Vec::new(), always: false, why: None };
        let body = EventBody::ApprovalRequested {
            approval_id: "allow-app".into(),
            request: Box::new(request),
            tool_use_id: None,
            asked_by: None,
        };
        let option = |label: &str, means: String| QuestionOption {
            label: label.into(),
            description: Some(means),
            preview: None,
        };
        let question = Question {
            text: format!("Let the agent use {app}?"),
            header: Some("Computer use".into()),
            options: vec![
                option("Allow in this chat", format!("It won't ask about {app} again in this chat")),
                option("Always allow in this project", format!("No chat in this project asks about {app} again")),
                option("Deny", "The agent is told it can't, and carries on".into()),
            ],
            choose: Choose::One,
            typed: TypedAnswer::Yes,
        };
        let Some(tool_use) = ToolUse::asking(&body, question) else {
            unreachable!("a call of an MCP server's tool is always asked about")
        };
        let panel = cx.new(|cx| {
            QuestionPanel::new(WeakEntity::new_invalid(), "allow-app".into(), Asks::ToolUse(tool_use), None, cx)
        });
        panel.into_any_element()
    })
}

/// A step in an app that failed, with the red line under it saying why, as a call that failed has.
pub fn failed_step(title: &'static str, label: &'static str, why: &'static str) -> Undecided {
    Undecided::new(move |window, cx| {
        in_a_chat(window)
            .child(call_line("failed-step", IconName::AppWindow, title).opens(false))
            .child(failed_line(label, why, window, cx))
            .into_any_element()
    })
}

/// The working line at the end of a turn, `so_far` into it, with what the agent is `doing` where it says.
pub fn working(so_far: &'static str, doing: Option<&'static str>) -> Undecided {
    Undecided::new(move |window, cx| {
        let mark = look::chat_mark(Signal::Working, Size::Inline, cx);
        let line_text = LineText::new(window, cx);
        working_line_of(mark, Some(so_far.to_string()), doing.map(str::to_string), &line_text, window, cx)
    })
}

/// A step the person wouldn't let the agent take, with what they said instead, as a refused tool's use has.
pub fn refused_step(title: &'static str, said: &'static str) -> Undecided {
    Undecided::new(move |window, cx| {
        in_a_chat(window)
            .child(call_line("refused-step", IconName::AppWindow, title).opens(false))
            .child(denied_line(Some(said), Some(said), window, cx))
            .into_any_element()
    })
}

/// From, then the chip of the chat that sent a prompt.
fn sent_by(chip: look::Chip, window: &Window, cx: &App) -> Div {
    let from = div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_faint).child("From");
    h_flex().gap(look::Space::Small).items_center().child(from).child(chip)
}

fn said(text: SharedString, window: &Window) -> Div {
    div().typeset(look::Type::Body, window).child(text)
}

/// A prompt you sent, as the app draws one now, so one another chat sent is seen beside it.
pub fn yours(text: impl Into<SharedString>) -> Undecided {
    let text = text.into();
    Undecided::new(move |window, cx| {
        prompt_row().child(narrowed(bubble(cx).child(said(text, window)))).into_any_element()
    })
}

/// A prompt another chat sent, in a bubble with an edge and no fill, at the right, with who sent it as its first line,
/// at the bubble's right, as O3 decided.
pub fn outlined_bubble_with_who_inside(from: look::Chip, text: impl Into<SharedString>) -> Undecided {
    let text = text.into();
    Undecided::new(move |window, cx| {
        let bubble = bubble(cx)
            .bg(gpui_kit::transparent_black())
            .border(look::EDGE)
            .border_color(look::colors(cx).control_edge)
            .child(sent_by(from, window, cx).justify_end())
            .child(said(text, window));
        prompt_row().child(narrowed(bubble)).into_any_element()
    })
}

/// How readily where a follow stands shrinks, against 1 for its chip, so it's cut off before the chip gives way, as a
/// call line's summary is.
const STANDS_GIVES_WAY: f32 = 1000.0;

/// What pointing at a follow's line says.
const FOLLOWS_UNTIL: &str = "Until it reaches what it follows until, telling the agent of each problem once";

/// A follow's line at the chat's end, with the ring a wait's line has, naming what it follows by its chip, then where
/// it stands, and Stop.
pub fn follow_line(chip: look::Chip, stands: impl Into<SharedString>) -> Undecided {
    let stands = stands.into();
    Undecided::new(move |window, cx| {
        let ring = look::task_ring(TaskRing::Watching, cx).into_any_element();
        let words = h_flex()
            .min_w_0()
            .gap(look::Space::Small)
            .child(div().flex_none().child("Following"))
            .child(chip.gives_way())
            .child(clipped(stands.to_string()).min_w_0().flex_shrink(STANDS_GIVES_WAY));
        let label = format!("Following, {stands}");
        in_the_background(("follow", &stands), ring, (words, label), FOLLOWS_UNTIL, Some(stop(&stands)), window, cx)
            .into_any_element()
    })
}

fn stop(key: &str) -> AnyElement {
    let id = ElementId::Name(format!("follow-stop/{key}").into());
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Small, "Stop")
        .tooltip("Stop following, and tell the agent")
        .into_any_element()
}
