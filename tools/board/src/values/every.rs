//! Each value a board can frame, as a type a board's outline names it by and the function a board calls.

use gpui_kit::{App, IntoElement, RenderOnce, Window};

/// A value a board frames: its type, which a board's outline names it by, and the function a board calls.
macro_rules! value {
    ($(#[$doc:meta])* $kind:ident, $made:ident, $drawn:path) => {
        $(#[$doc])*
        #[derive(IntoElement)]
        pub struct $kind;

        $(#[$doc])*
        #[must_use]
        pub fn $made() -> $kind {
            $kind
        }

        impl RenderOnce for $kind {
            fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
                $drawn(window, cx)
            }
        }
    };
}

value!(
    /// Every role of `look::Colors` by its name, grouped as `look` groups them, with its colour.
    Colours,
    colours,
    super::colours::drawn
);
value!(
    /// Every stop of the greys from the darkest, each with its number, its colour and the roles that are it.
    Greys,
    greys,
    super::made_colours::greys
);
value!(
    /// Every text role, from the faintest, with the contrast against the pane it's set to.
    TextColours,
    text_colours,
    super::made_colours::text
);
value!(
    /// Every tint of the brand's copper, with the contrast against the pane it's blended to.
    Tints,
    tints,
    super::made_colours::tints
);
value!(
    /// Every wash of copper over the pane, with how much copper is in it.
    Washes,
    washes,
    super::made_colours::washes
);
value!(
    /// Every `look::Strength` from the faintest, over five roles.
    Strengths,
    strengths,
    super::strengths::drawn
);
value!(
    /// Every `look::Space`, as the room between two blocks.
    Spaces,
    spaces,
    super::spaces::drawn
);
value!(
    /// Every `look::Corner`, on a square.
    Corners,
    corners,
    super::corners::drawn
);
value!(
    /// Every `look::Type`, set in a line of what it's for, with its font, size and weight.
    KindsOfText,
    kinds_of_text,
    super::kinds_of_text::drawn
);
value!(
    /// The same code at each `look::CodeLines`, so only how far apart its lines are differs.
    CodeLineSpacings,
    code_lines,
    super::code_lines::drawn
);
value!(
    /// Every `look::ControlSize`, as a button with words, the main button and a square one.
    Controls,
    controls,
    super::controls::drawn
);
value!(
    /// Every `look::BarSize` and `look::RowSize`, as a band that tall with a button in it.
    Heights,
    heights,
    super::heights::drawn
);
value!(
    /// Every `look::IconSize`, alone and beside the text it's set with.
    Icons,
    icons,
    super::icons::drawn
);
value!(
    /// Every duration of `look::motion` as a bar a pixel long for each millisecond, with the wait and the pace.
    Durations,
    durations,
    super::motions::durations
);
value!(
    /// The one curve a change follows, as how far it's gone against the time passed.
    Curve,
    curve,
    super::motions::curve
);
value!(
    /// Every `look::Width` as a band of rems from its narrowest, with where it starts in points at the reach it's
    /// drawn at.
    Widths,
    widths,
    super::widths::drawn
);
value!(
    /// Each of Markdown's headings, inline code, and the room between paragraphs and a list's items, as shares of the
    /// text they're in.
    Markdown,
    markdown,
    super::markdown::drawn
);
value!(
    /// What's raised over the rest, with its one shadow.
    Shadow,
    shadow,
    super::shadow::drawn
);
value!(
    /// The mark at work and at rest, and the app icon at every size, at rest and on an iPhone.
    Marks,
    marks,
    super::marks::drawn
);

value!(
    /// Motion held still for each kind of background work.
    TaskMarks,
    task_marks,
    super::marks::tasks
);
