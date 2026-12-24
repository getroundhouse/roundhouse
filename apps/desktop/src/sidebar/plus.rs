use client_ui::sidebar::{GroupHeading, workspace_plus};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, Div, ElementId, InteractiveElement as _, Stateful, Styled as _, Window};

use crate::app::AppView;
use crate::sides::Side;

pub(super) fn heading(
    heading: GroupHeading,
    id: ElementId,
    window: &mut Window,
    cx: &mut Context<AppView>,
    configure: impl FnOnce(look::Button, &Context<AppView>) -> look::Button,
) -> Stateful<Div> {
    let group = heading.id.clone();
    let focus = window.use_keyed_state(group.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true));
    let focus = focus.read(cx).clone();
    let focused = focus.is_focused(window) && window.last_input_was_keyboard();
    let plus = workspace_plus(id, Side::Left.width(cx), window, cx)
        .button(|button| configure(if focused { button } else { button.shown_while_over(group) }, cx));
    let highlight = look::Strength::Soft.of(look::colors(cx).brand);
    let foldable = heading.fold.is_some();
    heading
        .draw(plus, window, cx)
        .when(foldable, |row| row.track_focus(&focus).focus_visible(move |style| style.bg(highlight)))
}
