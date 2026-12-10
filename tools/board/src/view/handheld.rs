//! The parts a board draws at a handheld's sizes, each drawn by another process before the board is laid out, since a
//! process draws at one reach.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{AnyElement, App, Global, Image, IntoElement as _, Styled as _, Window, div, img, px};

use super::screens::points;
use crate::id::Id;

/// Each part's picture, by its ID.
#[derive(Clone, Default)]
pub(crate) struct AtAHandheld(pub(crate) HashMap<Id, HandheldPicture>);

#[derive(Clone)]
pub(crate) struct HandheldPicture {
    pub(crate) image: Arc<Image>,
    /// How big it is, in pixels.
    pub(crate) pixels: (u32, u32),
}

impl Global for AtAHandheld {}

/// The part's picture at its true size, a pixel of it to each of the window's.
pub(super) fn picture(id: &Id, window: &Window, cx: &App) -> AnyElement {
    let Some(picture) = cx.try_global::<AtAHandheld>().and_then(|pictures| pictures.0.get(id)) else {
        return div().into_any_element();
    };
    let (across, down) = points(picture.pixels, window.scale_factor());
    img(picture.image.clone()).flex_none().w(px(across)).h(px(down)).into_any_element()
}
