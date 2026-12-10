use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{CodeLines, Space, Type, Typeset as _};

use super::table::here;

const NAME_WIDTH: f32 = 80.0;
const WRITTEN_WIDTH: f32 = 60.0;

/// Wide enough for the longest line of [`CODE`].
fn sample_width(window: &Window) -> f32 {
    here(360.0, 420.0, window)
}

/// The same lines in each, so only how far apart they are differs.
const CODE: [&str; 4] =
    ["pub struct Workspace {", "    /// As the hub last saw it.", "    pub pull_request: Option<PullRequest>,", "}"];

fn sample(lines: CodeLines, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let [name, desk, handheld] = lines.written();
    let block = v_flex()
        .w(px(sample_width(window)))
        .flex_none()
        .px(Space::Medium)
        .py(Space::Small)
        .bg(colors.inset)
        .typeset_code(window, cx)
        .line_height(lines.height(window))
        .children(CODE.map(|line| div().child(line)));
    let label =
        div().w(px(NAME_WIDTH)).flex_none().typeset(Type::Detail, window).text_color(colors.text_muted).child(name);
    let written =
        div().w(px(WRITTEN_WIDTH)).flex_none().pl_3().typeset(Type::Detail, window).text_color(colors.text_faint);
    h_flex().items_start().child(label).child(block).child(written.child(here(desk, handheld, window)))
}

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    v_flex()
        .w(px(NAME_WIDTH + sample_width(window) + WRITTEN_WIDTH))
        .gap(Space::Large)
        .text_color(look::colors(cx).text)
        .children(CodeLines::ALL.iter().map(|&lines| sample(lines, window, cx)))
}
