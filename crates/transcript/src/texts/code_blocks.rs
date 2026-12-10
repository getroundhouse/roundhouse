//! The kit draws a block's actions in place of its language, so the app draws the language itself. Under touch nothing
//! hovers a block, so a long press on it copies it instead.

use gpui_kit::base::text::editor_host::{CODE_BLOCK_GROUP, CodeBlock, RenderContext};
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels, Styled,
    TestSupportExt as _, Window, div, px,
};
use look::{RightClickMenu as _, Typeset as _};

/// The kit gives this room to a block whose language it draws, so the language and the button sit above the code.
const ROOM: Pixels = px(28.0);

/// Over the size of the language, a detail: 14px at a desk.
const LINE: f32 = 1.17;

/// Where the kit draws a block's actions, so with [`LINE`] the line's middle is where the kit's own line for a language
/// has it.
const LINE_TOP: Pixels = px(8.0);

/// The kit's padding for the code, so the language starts where the code does.
const CODE_LEFT: Pixels = px(16.0);

pub(super) fn with_actions(context: RenderContext, window: &Window) -> RenderContext {
    let style = context.style();
    let code_block = style.code_block().clone().pt(ROOM).line_height(look::CodeLines::Chat.height(window));
    let roomy = style.clone().with_code_block(code_block);
    context.with_style(roomy).with_code_block_actions(actions).with_code_block_wrap(|block, drawn, window, cx| {
        let language = block.lang().filter(|lang| !lang.is_empty()).map(|lang| {
            line(window, cx)
                .id("code-block-language")
                .absolute()
                .top(LINE_TOP)
                .left(CODE_LEFT)
                .child(lang)
                .test_support()
        });
        drawn.children(language).test_support().copied_by_a_long_press(block.code(), window)
    })
}

/// The kit's context for drawing a code block with its actions, for one that isn't one of a text's blocks, such as a
/// diagram's that couldn't be drawn.
pub(crate) fn code_context(window: &Window, cx: &App) -> RenderContext {
    with_actions(RenderContext::from_app(cx), window)
}

/// A code block's actions: a copy button, shown while the pointer's over the block. Under touch, there's none.
fn actions(block: &CodeBlock, window: &mut Window, cx: &mut App) -> AnyElement {
    let copy = look::copy_button_shown_while_over(CODE_BLOCK_GROUP, "copy", block.code(), "Copy code", window, cx);
    // Centred on the line without making it taller, so the line sits where the language's does.
    let copy = copy.map(|copy| div().flex().items_center().h_0().child(copy));
    line(window, cx)
        .id("code-block-actions")
        // As far in from the block's edge as the kit draws its language.
        .pr(look::Space::XSmall)
        // A line's height, so the button is centred on it.
        .child(div().w_0().child("\u{a0}"))
        .children(copy)
        .test_support()
        .into_any_element()
}

fn line(window: &Window, cx: &App) -> gpui_kit::Div {
    h_flex()
        .line_height(look::Type::Detail.lines(LINE, window))
        .typeset(look::Type::Detail, window)
        .font_family(look::Type::Detail.family(cx))
        .text_color(look::colors(cx).text_muted)
}
