//! The app scenes available to each frame of a board.

use std::collections::HashMap;

use gpui_kit::{
    AnyElement, App, Global, ImageSource, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, div,
    img, px,
};
use look::{Corner, Space};

use super::canvas::{Canvas, OnCanvas as _};
use crate::model::{Cut, Scene};

/// One image per scene and view, shared by every cut.
#[derive(Clone, Default)]
pub(crate) struct SceneImages(pub(crate) HashMap<(String, bool), SceneImage>);

impl SceneImages {
    pub(crate) fn of(&self, scene: &Scene) -> Option<&SceneImage> {
        self.0.get(&(scene.name.clone(), scene.window))
    }
}

#[derive(Clone)]
pub(crate) struct SceneImage {
    pub(crate) source: ImageSource,
    /// How big it is, in pixels.
    pub(crate) pixels: (u32, u32),
}

impl Global for SceneImages {}

/// How wide a window's edge and a ring are, wide enough to show in a board fitted to a tab, where a point is a
/// fraction of a pixel.
const EDGE: f32 = 2.0;
const RING: f32 = 3.0;
/// How far outside its box a ring is drawn, so it's round what it names and not over it. A ring is in the text's
/// colour, which is no status's and not the focus ring's, so it isn't taken for part of the scene.
const ROUND: f32 = 4.0;

/// A picture at its true size, a pixel of it to each of the window's, or the part of it the board cuts
/// it to, over a caption that says whose picture it is. It's as wide as the picture, so it isn't stretched across what
/// it's in, and a note's dot lands on it. A whole window has an edge round it, since its ground is the board's, and
/// each ring is drawn over the picture.
pub(super) fn scene(scene: &Scene, window: &Window, cx: &App) -> AnyElement {
    let Some(image) = cx.try_global::<SceneImages>().and_then(|images| images.of(scene)) else {
        return div().into_any_element();
    };
    let colors = look::colors(cx);
    let (across, down) = points(image.pixels, window.scale_factor());
    let whole = img(image.source.clone()).flex_none().w(px(across)).h(px(down));
    let (width, height) = shown(scene.cut, (across, down));
    let mut picture = div().relative().flex_none().w(px(width)).h(px(height));
    picture = match scene.cut {
        Some(cut) => {
            let (x, y) = (px(f32::from(cut.x)), px(f32::from(cut.y)));
            picture.child(div().size_full().overflow_hidden().child(whole.absolute().left(-x).top(-y)))
        }
        None => picture.child(whole),
    };
    for ring in &scene.rings {
        let (left, top) = (f32::from(ring.x) - ROUND, f32::from(ring.y) - ROUND);
        let (wide, tall) = (f32::from(ring.width) + 2.0 * ROUND, f32::from(ring.height) + 2.0 * ROUND);
        let drawn = div().absolute().left(px(left)).top(px(top)).w(px(wide)).h(px(tall));
        picture = picture.child(drawn.border(px(RING)).border_color(colors.text).rounded(Corner::Control.radius()));
    }
    let edged = scene.window && scene.cut.is_none();
    let (picture, width) = if edged {
        let edge = div().flex_none().border(px(EDGE)).border_color(colors.control_edge).child(picture);
        (edge.into_any_element(), width + 2.0 * EDGE)
    } else {
        (picture.into_any_element(), width)
    };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width))
        .gap(Space::Small)
        .child(picture)
        .child(
            div().canvas(Canvas::Label, window).text_color(colors.text_muted).child(SharedString::from(caption(scene))),
        )
        .into_any_element()
}

fn caption(scene: &Scene) -> String {
    let window = if scene.window { ", in its window" } else { "" };
    let part = if scene.cut.is_some() { ", in part" } else { "" };
    format!("Scene · {}{window}{part}", scene.name)
}

/// How big what's shown of a picture `whole` points big is: the box it's cut to, or all of it.
pub(crate) fn shown(cut: Option<Cut>, whole: (f32, f32)) -> (f32, f32) {
    cut.map_or(whole, |cut| (f32::from(cut.width), f32::from(cut.height)))
}

/// How big an image of `pixels` is at its true size, in points of a window that draws `scale` pixels to a point, as the
/// gallery's does.
#[expect(clippy::cast_precision_loss, reason = "a picture's pixels, well under f32's whole numbers")]
pub(crate) fn points(pixels: (u32, u32), scale: f32) -> (f32, f32) {
    (pixels.0 as f32 / scale, pixels.1 as f32 / scale)
}
