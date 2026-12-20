//! A bitmap fits the column as one picture. An SVG keeps its paths so the column and the opened view can each
//! draw it at the resolution they need.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, ClickEvent, Div, InteractiveElement as _, IntoElement as _, ObjectFit, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, img, px,
};
use look::{Hand as _, pixels};

use super::drawable::{Decoded, Drawable, Picture};
use super::opened::open;

/// The caller decides what size it's drawn at.
pub(crate) fn opening(frame: Stateful<Div>, picture: impl Into<Picture>) -> Stateful<Div> {
    let picture = picture.into();
    frame.hand().on_click(move |_: &ClickEvent, window, cx| open(picture.clone(), window, cx))
}

/// Draws `picture` up to its own width, and opens it on a click, so one made smaller to fit can be seen as big as it
/// is.
pub(crate) fn whole(frame: Stateful<Div>, picture: impl Into<Picture>) -> AnyElement {
    let picture = picture.into();
    let (width, shape) = (pixels(picture.size.width), picture.size.shape());
    let drawn = drawn(&picture.image);
    let shown = opening(frame, picture).w_full().max_w(px(width)).aspect_ratio(shape).child(drawn).test_support();
    // In a row, since in a column the layout takes its height from the column's width rather than its own width, which
    // leaves a gap under an image narrower than the column.
    h_flex().w_full().child(shown).into_any_element()
}

/// Known by a name, which is what GPUI keeps an animated one's place by from one frame to the next, so a GIF moves.
pub(crate) fn drawn(image: &Drawable) -> AnyElement {
    match image {
        Drawable::Decoded(Decoded::Drawing(drawing)) => {
            image_view::Picture::Drawing(drawing.clone()).element().size_full().into_any_element()
        }
        Drawable::Undecoded(_) | Drawable::Decoded(Decoded::Whole(_) | Decoded::Shrunk { .. }) => {
            img(image.inline()).id("image").size_full().object_fit(ObjectFit::Contain).into_any_element()
        }
    }
}
