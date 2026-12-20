use gpui_kit::{App, ParentElement as _, Styled as _, Window, div};
use look::{Type, Typeset as _};

/// The line stays in the transcript.
pub fn agent_change(from: &str, to: &str, window: &Window, cx: &App) -> look::Line {
    let colors = look::colors(cx);
    let words = format!("Switched from {from} to {to}");
    let middle = div().typeset(Type::Detail, window).text_color(colors.text_faint).child(words);
    look::line().middle(middle)
}
