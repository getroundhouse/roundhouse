use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{AppContext as _, Div, IntoElement, ParentElement as _, SharedString, WeakEntity, Window, div};
use look::on_boards::Undecided;
use look::{LineText, Shaped as _, Signal, Size, Type, Typeset as _};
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
            recommended: false,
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

/// The prompt with a card's corners on the lighter wash. Its text and spacing stay as they are in the chat.
pub fn quiet_prompt(text: impl Into<SharedString>) -> Undecided {
    let text = text.into();
    Undecided::new(move |window, cx| {
        use gpui_kit::Styled as _;
        let fill = look::on_boards::Surfaces::from(look::colors(cx)).prompt;
        bubble(cx).corners(look::Corner::Card).bg(fill).child(said(text, window)).into_any_element()
    })
}

/// The prompt with its real column alignment and line wrapping.
pub fn sent_prompt(text: impl Into<SharedString>) -> Undecided {
    let prompt = quiet_prompt(text);
    Undecided::new(move |_, _| prompt_row().child(narrowed(prompt)).into_any_element())
}

/// A prompt another chat's agent wrote, as the app draws one, with `from`, that chat's chip, as [`yours`] is drawn.
pub fn from_a_chat(from: look::Chip, text: impl Into<SharedString>) -> Undecided {
    let text = text.into();
    Undecided::new(move |window, cx| {
        let bubble = outlined(bubble(cx), cx).child(sent_by(from, window, cx)).child(said(text, window));
        prompt_row().child(narrowed(bubble)).into_any_element()
    })
}
