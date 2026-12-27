//! Shared geometry for Settings. Widths apply after the sidebar and any project or app navigation.
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, Window, div, px,
};
use look::{Lined as _, Space, Type, Typeset as _};

use super::account_row::Columns;

pub(super) const FORM: Pixels = px(880.0);
pub(super) const RECORDS: Pixels = px(1040.0);
pub(super) const HELP: Pixels = px(600.0);

pub(super) fn title(text: impl Into<SharedString>, window: &Window) -> Div {
    div().flex_1().min_w_0().typeset(Type::PageTitle, window).child(text.into())
}

/// With what the page is `about` under its title.
pub(super) fn introduced(text: impl Into<SharedString>, about: Option<SharedString>, window: &Window, cx: &App) -> Div {
    let about = about.map(|about| div().max_w(px(720.0)).text_color(look::colors(cx).text_muted).child(about));
    v_flex().gap(Space::Small).child(h_flex().child(title(text, window))).children(about)
}

pub(super) fn header(text: impl Into<SharedString>, action: impl IntoElement, window: &Window) -> Div {
    h_flex().gap(Space::Large).child(title(text, window)).child(action)
}

pub(super) fn page(width: Pixels) -> Div {
    v_flex().w_full().max_w(width).gap(Space::XXLarge)
}

pub(super) const LIST_WIDTH: Pixels = px(260.0);

const MIN_DETAIL: Pixels = px(580.0);

pub(super) fn fits_beside_list(width: Pixels) -> bool {
    width >= LIST_WIDTH + Space::XXLarge.size() + MIN_DETAIL
}

pub(super) fn provider_width(width: Pixels) -> Pixels {
    (width - Space::XXLarge.size() - MIN_DETAIL).clamp(LIST_WIDTH, px(360.0))
}

pub(super) fn rail(cx: &App) -> Div {
    v_flex().flex_none().w(LIST_WIDTH).pr(Space::XLarge).line_right(cx)
}

#[derive(Clone, Copy)]
pub(super) struct Collection {
    split: bool,
    pub(super) columns: Option<Columns>,
}

impl Collection {
    pub(super) fn new(width: Pixels, editing: bool, columns: Columns) -> Self {
        let split = editing && fits_beside_list(width);
        Self { split, columns: (!split && width >= px(640.0)).then_some(columns) }
    }

    pub(super) fn show(self, list: Div, editor: Option<AnyElement>, cx: &App) -> Div {
        let Some(editor) = editor else { return list };
        if self.split {
            let rail = rail(cx).child(list);
            h_flex().items_start().gap(Space::XXLarge).child(rail).child(div().flex_1().min_w_0().child(editor))
        } else {
            v_flex().gap(Space::XXLarge).child(editor).child(list)
        }
    }
}
