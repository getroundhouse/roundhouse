use std::rc::Rc;

use gpui_kit::component::tooltip::TooltipStyle;
use gpui_kit::{IntoElement as _, ParentElement as _, Pixels, Styled as _, div, px};

use crate::colors::Colors;
use crate::dimensions::Reach;
use crate::keys::{KeyKind, key};
use crate::raised::shadow;
use crate::shape::{Corner, Shaped as _};
use crate::space::Space;
use crate::typography::{Type, typeset_at};

/// The widest a tooltip gets, so one that says more than a few words reads as a line or two.
pub(super) const WIDEST: Pixels = px(320.0);
/// A control's corner, since it's small.
pub(super) const CORNER: Corner = Corner::Control;

/// The kit holds one for the whole app, so its text is sized for the reach the app was given, not a window's.
pub(crate) fn style(colors: &Colors, reach: Reach) -> TooltipStyle {
    let shaped = div()
        .bg(colors.raised)
        .border_color(colors.edge)
        .text_color(colors.text)
        .shadow(shadow(colors))
        .corners(CORNER)
        .px(Space::Small)
        .py(Space::XSmall)
        .max_w(WIDEST);
    let mut shaped = typeset_at(shaped, Type::Detail, reach);
    TooltipStyle {
        style: Some(gpui_kit::Styled::style(&mut shaped).clone()),
        key: Some(Rc::new(|stroke, _, cx| {
            let binding = stroke.unparse(cx.platform_info().os);
            div().child(key(KeyKind::Plain, binding)).into_any_element()
        })),
    }
}
