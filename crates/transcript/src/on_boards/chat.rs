use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Div, IntoElement, ParentElement as _, SharedString, Styled as _, WeakEntity, Window, div,
};
use look::on_boards::Undecided;
use look::{LineText, RowSize, Signal, Size, Space, Type, Typeset as _};
use protocol::capability::approvals::{Asks as Asking, Request};
use protocol::capability::asking::{Choose, Question, QuestionOption, TypedAnswer};
use protocol::capability::calls::Call;
use protocol::event::EventBody;
use serde_json::json;

use crate::questions::{Asks, ToolUse};
use crate::rows::{bubble, denied_line, failed_line, narrowed, outlined, prompt_row, sent_by, working_line_of};
use crate::{QuestionPanel, call_line};

/// A call's line and the lines under it, which take their text from the chat they're in.
fn in_a_chat(window: &Window) -> Div {
    v_flex().typeset(Type::Body, window)
}

/// An answer or an update the hub sent to the chat. The rule occupies the column where an action has its icon,
/// spanning every line of the update. Keep the sender with its verb when the subject moves to the next line.
pub fn incoming(
    sender: Option<look::Chip>,
    words: &'static str,
    subject: Option<look::Chip>,
    detail: Option<&'static str>,
) -> Undecided {
    Undecided::new(move |window, cx| {
        let line = || h_flex().min_w_0().max_w_full().gap(Space::Small).min_h(RowSize::Small.height(window));
        let body = h_flex().flex_wrap().gap_x(Space::Small.size()).typeset(Type::Body, window);
        let mut body = match (sender, subject) {
            (Some(chat), Some(subject)) => {
                body.child(line().child(chat.gives_way()).child(words)).child(line().child(subject.gives_way()))
            }
            (Some(chat), None) => body.child(line().child(chat.gives_way())).child(line().child(words)),
            (None, subject) => body.child(line().child(words).children(subject.map(look::Chip::gives_way))),
        };
        let colors = look::colors(cx);
        if let Some(detail) = detail {
            body = body
                .child(line().text_color(colors.text_muted).child(div().min_w_0().whitespace_normal().child(detail)));
        }
        let mark = Size::Inline.width(window);
        let rule = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(mark / 2.0)
            .border_l(look::QUOTE_RULE)
            .border_color(colors.text_faint);
        div().relative().pl(mark + Space::Small.size()).child(rule).child(body).into_any_element()
    })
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

fn said(text: SharedString, window: &Window) -> Div {
    div().typeset(look::Type::Body, window).child(text)
}

/// A prompt you sent, as the app draws one, so one another chat sent is seen beside it. A board can't draw the
/// transcript's row, which needs the chat it's in, so this sets the words in the row's bubble.
pub fn yours(text: impl Into<SharedString>) -> Undecided {
    let text = text.into();
    Undecided::new(move |window, cx| {
        prompt_row().child(narrowed(bubble(cx).child(said(text, window)))).into_any_element()
    })
}

/// A prompt another chat's agent wrote, as the app draws one, with `from`, that chat's chip, as [`yours`] is drawn.
pub fn from_a_chat(from: look::Chip, text: impl Into<SharedString>) -> Undecided {
    let text = text.into();
    Undecided::new(move |window, cx| {
        let bubble = outlined(bubble(cx), cx).child(sent_by(from, window, cx)).child(said(text, window));
        prompt_row().child(narrowed(bubble)).into_any_element()
    })
}
