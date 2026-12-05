//! The screens a board shows, read once before it's laid out, so each frame draws them without reading a file's size
//! again.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::{AnyElement, App, Global, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window};
use gpui_kit::{div, img, px};
use look::{Space, Type, Typeset as _};

use crate::model::Screen;

/// Each screen the board shows, by its name.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScreenImages(pub(crate) HashMap<String, ScreenImage>);

#[derive(Clone, Debug)]
pub(crate) struct ScreenImage {
    pub(crate) file: PathBuf,
    /// How big it is, in pixels.
    pub(crate) pixels: (u32, u32),
}

impl Global for ScreenImages {}

/// The gallery's picture at its true size, a pixel of it to each of the window's, or the part of it the board cuts
/// it to, over a caption that says whose picture it is. It's as wide as the picture, so it isn't stretched across what
/// it's in, and a note's dot lands on it.
pub(super) fn screen(screen: &Screen, window: &Window, cx: &App) -> AnyElement {
    let Some(image) = cx.try_global::<ScreenImages>().and_then(|images| images.0.get(&screen.name)) else {
        return div().into_any_element();
    };
    let (across, down) = points(image.pixels, window.scale_factor());
    let whole = img(image.file.clone()).flex_none().w(px(across)).h(px(down));
    let (picture, width, caption) = match screen.cut {
        Some(cut) => {
            let (x, y) = (px(f32::from(cut.x)), px(f32::from(cut.y)));
            let (width, height) = (px(f32::from(cut.width)), px(f32::from(cut.height)));
            let shown = div().relative().flex_none().overflow_hidden().w(width).h(height);
            let shown = shown.child(whole.absolute().left(-x).top(-y)).into_any_element();
            (shown, width, format!("Gallery · {}, in part", screen.name))
        }
        None => (whole.into_any_element(), px(across), format!("Gallery · {}", screen.name)),
    };
    let colors = look::colors(cx);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(width)
        .gap(Space::Small)
        .child(picture)
        .child(div().typeset(Type::Detail).text_color(colors.text_muted).child(SharedString::from(caption)))
        .into_any_element()
}

/// How big an image of `pixels` is at its true size, in points of a window that draws `scale` pixels to a point, as the
/// gallery's does.
#[expect(clippy::cast_precision_loss, reason = "a picture's pixels, well under f32's whole numbers")]
pub(crate) fn points(pixels: (u32, u32), scale: f32) -> (f32, f32) {
    (pixels.0 as f32 / scale, pixels.1 as f32 / scale)
}
