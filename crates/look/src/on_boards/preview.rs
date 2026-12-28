use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};

use super::Undecided;
use crate::controls::{compact, preview};
use crate::{AppIconSize, AppIconStyle, ButtonKind, Corner, Shaped as _, Space, app_icon, colors};

#[derive(Clone, Copy, Debug)]
pub enum PreviewState {
    Rest,
    OverImage,
    OverButton,
    Pressed,
    Focus,
}

pub fn preview_sample(state: PreviewState) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let (hover, pressed) = compact::fills(c);
        let fill = match state {
            PreviewState::Rest | PreviewState::OverImage | PreviewState::Focus => c.raised,
            PreviewState::OverButton => hover,
            PreviewState::Pressed => pressed,
        };
        let close = compact::with_fill("remove", IconName::Close, fill, window, cx)
            .accessibility_label("Remove icon.png")
            .when(matches!(state, PreviewState::Rest), |b| b.shown_while_over(preview::PREVIEW))
            .when(matches!(state, PreviewState::Focus), |b| b.kit(|k| ButtonKind::Borderless.focused(k, c)));
        let image =
            div().corners(Corner::Control).bg(c.pane).child(app_icon(AppIconStyle::Idle, AppIconSize::Px128, cx));
        div()
            .flex()
            .p(Space::Large)
            .bg(c.inset)
            .corners(Corner::Control)
            .child(preview::placed(image, close, window))
            .into_any_element()
    })
}
