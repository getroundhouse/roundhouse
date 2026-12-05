//! In its column an image is drawn whole, as one picture, by GPUI's own element, which plays a GIF. One too big for
//! that is held as a smaller copy to draw there.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, ClickEvent, Div, Img, InteractiveElement as _, IntoElement as _, ObjectFit, ParentElement as _,
    Stateful, StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, img, px,
};
use look::{Hand as _, pixels};

use super::held::Held;
use super::opened::open;

/// `covers` is the image's pixels, turned as its orientation says. The caller decides what size it's drawn at.
pub(crate) fn opening(frame: Stateful<Div>, image: impl Into<Held>, covers: (u32, u32)) -> Stateful<Div> {
    let image = image.into();
    frame.hand().on_click(move |_: &ClickEvent, window, cx| open(image.clone(), covers, window, cx))
}

/// Draws `image` up to its own width, and opens it on a click, so one made smaller to fit can be seen as big as it is.
pub(crate) fn whole(frame: Stateful<Div>, image: impl Into<Held>, covers: (u32, u32)) -> AnyElement {
    let image = image.into();
    let (width, height) = (pixels(covers.0), pixels(covers.1));
    let drawn = picture(&image).size_full().object_fit(ObjectFit::Contain);
    let shown = opening(frame, image, covers)
        .w_full()
        .max_w(px(width))
        .aspect_ratio(width / height)
        .child(drawn)
        .test_support();
    // In a row, since in a column the layout takes its height from the column's width rather than its own width, which
    // leaves a gap under an image narrower than the column.
    h_flex().w_full().child(shown).into_any_element()
}

/// Known by a name, which is what GPUI keeps an animated one's place by from one frame to the next, so a GIF moves.
pub(crate) fn picture(image: &Held) -> Stateful<Img> {
    img(image.inline()).id("image")
}
