//! A bitmap fits the column as one picture. An SVG keeps its paths so the column and the opened view can each
//! draw it at the resolution they need.

use client_ui::ImageMenu;
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, ClickEvent, Div, InteractiveElement as _, IntoElement as _, ObjectFit, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, Window, img, px,
};
use look::{Hand as _, pixels};

use super::drawable::{Decoded, Drawable, Picture};
use super::opened::open;

/// Takes a `frame` of the size it's drawn at, holding what's drawn.
pub(crate) fn opening(frame: Stateful<Div>, picture: Picture, menu: ImageMenu, window: &Window) -> AnyElement {
    let opened = menu.clone();
    let frame = frame.hand().on_click(move |_: &ClickEvent, window, cx| {
        open(picture.clone(), opened.clone(), window, cx);
    });
    menu.on(frame.test_support(), window)
}

/// Draws `picture` up to its own width, and opens it on a click, so one made smaller to fit can be seen as big as it
/// is.
pub(crate) fn whole(frame: Stateful<Div>, picture: impl Into<Picture>, menu: ImageMenu, window: &Window) -> AnyElement {
    let picture = picture.into();
    let (width, shape) = (pixels(picture.size.width), picture.size.shape());
    let frame = frame.w_full().max_w(px(width)).aspect_ratio(shape).child(drawn(&picture));
    let shown = opening(frame, picture, menu, window);
    // In a row, since in a column the layout takes its height from the column's width rather than its own width, which
    // leaves a gap under an image narrower than the column.
    h_flex().w_full().child(shown).into_any_element()
}

/// Known by a name, which is what GPUI keeps an animated one's place by from one frame to the next, so a GIF moves.
pub(crate) fn drawn(picture: &Picture) -> AnyElement {
    match &picture.image {
        Drawable::Decoded(Decoded::Drawing(drawing)) => {
            image_view::Picture::Drawing(drawing.clone()).element().size_full().into_any_element()
        }
        Drawable::Undecoded | Drawable::Decoded(Decoded::Whole(_) | Decoded::Shrunk(_)) => {
            img(picture.inline()).id("image").size_full().object_fit(ObjectFit::Contain).into_any_element()
        }
    }
}
