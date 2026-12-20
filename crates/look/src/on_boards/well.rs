//! A list set into a dialog as the composer is set into the pane: one edge round a search, rows, and what's under a
//! rule. And a control under its label.

use gpui_kit::component::input::InputState;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{AppContext as _, IntoElement, ParentElement as _, SharedString, Styled as _, div};

use super::Undecided;
use crate::{ControlSize, Corner, EDGE, FieldKind, ROWS_INSET, Shaped as _, Space, Type, Typeset as _, colors};

/// The search at the top of a well, which has no box round it.
pub fn search_row(placeholder: impl Into<SharedString>) -> Undecided {
    let placeholder = placeholder.into();
    Undecided::new(move |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let field = crate::field("well-search", &input, FieldKind::Bare, ControlSize::Large).icon(IconName::Search);
        // Its icon is over the rows' checkboxes, and its words over their names.
        div().w_full().py(ROWS_INSET).child(div().mx(-ROWS_INSET.size()).child(field)).into_any_element()
    })
}

/// The rule between a well's parts.
pub fn well_rule() -> Undecided {
    Undecided::new(move |_, cx| div().w_full().h(EDGE).bg(colors(cx).edge).into_any_element())
}

/// A well's rows, inset from its edge as a list's are.
pub fn well_rows(rows: impl IntoIterator<Item = Undecided>) -> Undecided {
    let rows: Vec<Undecided> = rows.into_iter().collect();
    Undecided::new(move |_, _| v_flex().w_full().p(ROWS_INSET).children(rows).into_any_element())
}

/// What's set into a dialog: one edge round a search, rows and what's under a rule, so they read as one thing.
pub fn well(parts: impl IntoIterator<Item = Undecided>) -> Undecided {
    let parts: Vec<Undecided> = parts.into_iter().collect();
    Undecided::new(move |_, cx| {
        let colors = colors(cx);
        v_flex()
            .w_full()
            .overflow_hidden()
            .corners(Corner::Card)
            .border(EDGE)
            .border_color(colors.control_edge)
            .bg(colors.inset)
            .children(parts)
            .into_any_element()
    })
}

/// A control under its label, with a hint under it where there is one, as Settings' fields are.
pub fn captioned(label: impl Into<SharedString>, control: Undecided, hint: impl Into<SharedString>) -> Undecided {
    let (label, hint) = (label.into(), hint.into());
    Undecided::new(move |window, cx| {
        let faint = colors(cx).text_faint;
        let hint = (!hint.is_empty()).then(|| div().typeset(Type::Detail, window).text_color(faint).child(hint));
        v_flex()
            .w_full()
            .gap(Space::Small)
            .child(div().emphasis().child(label))
            .child(control)
            .children(hint)
            .into_any_element()
    })
}
