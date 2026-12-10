//! The pictures of what a board draws at a handheld's sizes, drawn before it's laid out.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::{Image, ImageFormat};
use image::ImageReader;
use look::Reach;

use super::error::RenderError;
use crate::id::Id;
use crate::model::{Board, Element, Node, elements};
use crate::outline::Handheld;
use crate::view::{AtAHandheld, HandheldPicture};

/// Each part that's `.handheld()`, drawn by `drawer`. A board drawn at a handheld's `reach` draws them itself, so it
/// needs none.
pub(super) fn pictures(board: &Board, drawer: Option<&Handheld>, reach: Reach) -> Result<AtAHandheld, RenderError> {
    let mut pictures = HashMap::new();
    if reach == Reach::Handheld {
        return Ok(AtAHandheld(pictures));
    }
    for id in at_a_handheld(board) {
        let drawer = drawer.ok_or_else(|| RenderError::NoHandheld { id: id.clone() })?;
        let failed = |why: String| RenderError::Handheld { id: id.clone(), why };
        let png = drawer.drawn(id).map_err(failed)?;
        let read = ImageReader::with_format(Cursor::new(&png), image::ImageFormat::Png);
        let pixels = read.into_dimensions().map_err(|error| failed(error.to_string()))?;
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, png));
        pictures.insert(id.clone(), HandheldPicture { image, pixels });
    }
    Ok(AtAHandheld(pictures))
}

fn at_a_handheld(board: &Board) -> Vec<&Id> {
    elements(board)
        .into_iter()
        .filter_map(|walked| match walked.element {
            Element::Node(Node::Component(component)) if component.handheld => Some(&component.id),
            Element::Section(_)
            | Element::Question(_)
            | Element::Choice(_)
            | Element::Note(_)
            | Element::Rail(_)
            | Element::Arranged(_)
            | Element::Node(_) => None,
        })
        .collect()
}
