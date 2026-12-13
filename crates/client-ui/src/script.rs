use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::input::{
    Editor, EditorLineNumberRenderer, EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputEditorStyle,
    InputHighlighter, Rope,
};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, HighlightStyle, ParentElement as _, Pixels, ShapedLine, SharedString,
    Styled as _, TextStyle, Window, div,
};
use look::{CodeLines, Corner, EDGE, IconSizing as _, Lined as _, Shaped as _, Space, Type, Typeset as _};

#[derive(Default)]
struct Shell(look::Spans);

impl InputHighlighter for Shell {
    fn language(&self) -> SharedString {
        "bash".into()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, _: bool, _: &mut Window, _: &mut Context<EditorState>) {
        self.0 = look::highlight("bash", &text.to_string());
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> look::Spans {
        let mut spans = Vec::new();
        let mut cursor = range.start;
        for (bytes, style) in &self.0 {
            let start = bytes.start.max(range.start);
            let end = bytes.end.min(range.end);
            if start >= end {
                continue;
            }
            if cursor < start {
                spans.push((cursor..start, HighlightStyle::default()));
            }
            spans.push((start..end, *style));
            cursor = end;
        }
        if cursor < range.end {
            spans.push((cursor..range.end, HighlightStyle::default()));
        }
        spans
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

pub fn shell_editor(text: String, window: &mut Window, cx: &mut App) -> Entity<EditorState> {
    let colors = look::colors(cx);
    let style = InputEditorStyle {
        foreground: colors.text,
        muted_foreground: colors.text_faint,
        background: colors.inset,
        editor_gutter_background: Some(colors.inset),
        editor_active_line: Some(look::Strength::XXSoft.of(colors.text)),
        selection: colors.selection(),
        caret: colors.brand,
        ..InputEditorStyle::default()
    };
    cx.new(|cx| {
        let mut state = EditorState::new(window, cx)
            .language("bash")
            .line_number(true)
            .folding(false)
            .active_line_only_when_focused(true)
            .default_value(text);
        state.set_editor_style(style);
        state.set_highlighter_factory(Rc::new(|_| Some(Box::<Shell>::default())), cx);
        state
    })
}

struct LineNumbers;

impl EditorLineNumberRenderer for LineNumbers {
    fn measure_line_numbers(&self, digits: usize, body: &TextStyle, window: &Window) -> (Pixels, Pixels) {
        let (lane, _) = ().measure_line_numbers(digits, body, window);
        (lane, Space::Large.size())
    }

    fn shape_line_number(
        &self,
        number: usize,
        active: bool,
        body: &TextStyle,
        window: &Window,
        cx: &App,
    ) -> ShapedLine {
        let colors = look::colors(cx);
        let color = if active { colors.text_muted } else { colors.text_faint };
        ().shape_line_number(number, active, &TextStyle { color, ..body.clone() }, window, cx)
    }
}

pub fn shell_field(state: &Entity<EditorState>, changed: bool, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let line = CodeLines::File.height(window);
    let editor = div()
        .typeset_code(window, cx)
        .line_height(line)
        .h(line * 6.0)
        .child(Editor::new(state).with_line_number_renderer(LineNumbers));
    let cursor = state.read(cx).cursor_position();
    let status = h_flex()
        .line_over(cx)
        .px(Space::Medium)
        .py(Space::XSmall)
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .text_color(colors.text_muted)
        .child(Icon::new(IconName::Terminal).sized(look::IconSize::Small, window))
        .child("Bash")
        .child(div().flex_1())
        .child(format!("Ln {}, Col {}", cursor.line + 1, cursor.character + 1));
    let edge = if changed { colors.brand } else { colors.control_edge };
    v_flex()
        .w_full()
        .overflow_hidden()
        .corners(Corner::Control)
        .border(EDGE)
        .border_color(edge)
        .bg(colors.inset)
        .child(div().py(Space::Small).child(editor))
        .child(status)
}
