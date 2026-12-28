//! Hold the close button in one state while the rest of the toast draws as usual.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{IntoElement as _, Styled};

use super::{ButtonState, Undecided};
use crate::{ButtonKind, Toast, ToastKind, colors, surfaces, toast};

pub fn archive_toast() -> Toast {
    toast("archive", ToastKind::Warning, "Couldn’t archive alder").detail("because its folder is in use.")
}

pub fn search_toast() -> Toast {
    toast("search", ToastKind::Information, "Couldn’t open ash.").detail("The search result is out of date.")
}

pub fn toast_sample(mut toast: Toast, state: ButtonState) -> Undecided {
    Undecided::new(move |_, cx| {
        let c = colors(cx);
        let kind = ButtonKind::Quiet;
        toast.dismiss = toast.dismiss.kit(|button| {
            button
                .when_some(state.fill(kind, surfaces(cx), c), Styled::bg)
                .when(matches!(state, ButtonState::Focus), |button| kind.focused(button, c))
        });
        toast.into_any_element()
    })
}
