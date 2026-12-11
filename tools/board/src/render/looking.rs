//! What an agent looks at in place of the whole board, which is too big a picture to read: one part where it is, the
//! whole board shrunk with its sections and questions marked, and parts side by side.

use gpui_kit::{Bounds, HeadlessAppContext, Pixels, point, px, size};
use image::{DynamicImage, RgbaImage};

use super::drawing::{PIECE, Rendered, SCALE, address, in_pieces, lay_out, whole};
use super::error::RenderError;
use super::laid::{Laid, measured_elements};
use super::placed::placed;
use super::sheet::{Mark, Sheet, Shown, picture};
use super::warnings::warnings;
use crate::id::Id;
use crate::model::{Address, Board, Element, elements};
use crate::outline::Checked;

/// How much of what's round a part `look` shows with it, in points, so the part is seen where it is.
const AROUND: f32 = 32.0;
/// The most pixels on a side of a picture an agent reads as it is. A bigger one is shrunk before the agent sees it, so
/// its words blur.
pub const READ_WHOLE: u16 = 2000;
/// A sheet is fitted to [`READ_WHOLE`] within this many layouts, since only its pictures shrink, not its words.
const FITTINGS: usize = 4;

/// The element with the ID `id` at its true size, where it is on the board, with a margin of what's round it.
pub fn look(board: &Checked, id: &Id) -> Result<Rendered, RenderError> {
    let (mut cx, laid) = lay_out(board, None)?;
    let made = board.board();
    let at = address(&made, id)?;
    let region = region(&made, &laid, &at, id, AROUND)?;
    let image = in_pieces(&mut cx, board, &laid, None, region, PIECE)?;
    let placed = placed(&made, &laid, region).into_iter().filter(|placed| at.holds(&placed.address)).collect();
    Ok(Rendered { image, warnings: warnings(&made, &laid, &[at]), scale: 1.0, placed })
}

/// The whole board, shrunk to be read as one picture, with each section and question marked with its ID, or a section
/// that has none with its title.
pub fn overview(board: &Checked) -> Result<Rendered, RenderError> {
    let (mut cx, laid) = lay_out(board, None)?;
    let made = board.board();
    let image = whole(&mut cx, board, &laid, None, PIECE)?;
    let marks = elements(&made)
        .into_iter()
        .filter_map(|walked| {
            let label = match walked.element {
                Element::Section(section) => {
                    section.id.as_ref().map_or_else(|| format!("\"{}\"", section.title), |id| format!("#{id}"))
                }
                Element::Question(question) => format!("#{}", question.id),
                Element::Choice(_) | Element::Note(_) | Element::Rail(_) | Element::Arranged(_) | Element::Node(_) => {
                    return None;
                }
            };
            let bounds = laid.bounds(&walked.address)?;
            Some(Mark { label, bounds: Bounds::new(bounds.origin - laid.drawn.origin, bounds.size) })
        })
        .collect();
    let (image, scale) = fitted(&mut cx, vec![Part { label: None, image, marks }])?;
    Ok(Rendered { image, warnings: warnings(&made, &laid, &[]), scale, placed: Vec::new() })
}

/// The elements with the IDs `ids` on one picture, each under its ID, all at one scale: their true size, or less where
/// that's more than an agent reads whole. They're side by side, unless one under another draws them bigger.
pub fn compare(board: &Checked, ids: &[Id]) -> Result<Rendered, RenderError> {
    let (mut cx, laid) = lay_out(board, None)?;
    let made = board.board();
    let mut parts = Vec::new();
    let mut within = Vec::new();
    for id in ids {
        let at = address(&made, id)?;
        let region = region(&made, &laid, &at, id, 0.0)?;
        let image = in_pieces(&mut cx, board, &laid, None, region, PIECE)?;
        parts.push(Part { label: Some(format!("#{id}")), image, marks: Vec::new() });
        within.push(at);
    }
    let (image, scale) = fitted(&mut cx, parts)?;
    Ok(Rendered { image, warnings: warnings(&made, &laid, &within), scale, placed: Vec::new() })
}

/// The element's box and `around` more on every side, in whole points, as far as the board goes.
fn region(board: &Board, laid: &Laid, at: &Address, id: &Id, around: f32) -> Result<Bounds<Pixels>, RenderError> {
    let Some(bounds) = laid.bounds(at) else {
        let holders = measured_elements(board, laid);
        let drawn_by = holders.iter().rev().find(|(address, _, bounds)| address.holds(at) && bounds.is_some());
        let component = drawn_by.map_or_else(|| "a component".to_string(), |(_, label, _)| label.clone());
        return Err(RenderError::InAComponent { id: id.clone(), component });
    };
    let (left, top) = ((bounds.left() - px(around)).floor(), (bounds.top() - px(around)).floor());
    let (right, bottom) = ((bounds.right() + px(around)).ceil(), (bounds.bottom() + px(around)).ceil());
    let drawn = laid.drawn;
    let (left, top) = (left.max(drawn.left()), top.max(drawn.top()));
    let (right, bottom) = (right.min(drawn.right().ceil()), bottom.min(drawn.bottom().ceil()));
    Ok(Bounds::new(point(left, top), size(right - left, bottom - top)))
}

/// A picture for a sheet, at its true size.
struct Part {
    label: Option<String>,
    image: RgbaImage,
    /// In points of the picture at its true size.
    marks: Vec<Mark>,
}

/// The parts on one sheet, and the scale they're drawn at: 1, or less where the sheet would be more than an agent
/// reads whole. They're side by side, unless they're drawn bigger one under another.
fn fitted(cx: &mut HeadlessAppContext, parts: Vec<Part>) -> Result<(RgbaImage, f32), RenderError> {
    let (across, down) = (fitting(cx, &parts, false)?, fitting(cx, &parts, true)?);
    let (scale, down) = if down > across { (down, true) } else { (across, false) };
    if scale < 1.0 {
        return Ok((drawn_sheet(parts, scale, down).drawn(cx)?, scale));
    }
    // Nothing is shrunk, so each picture is drawn from its pixels as they are.
    let shown = measured_sheet(&parts, 1.0, down).shown.into_iter().zip(parts);
    let shown = shown.map(|(shown, part)| Shown { picture: Some(picture(part.image)), ..shown }).collect();
    Ok((Sheet { shown, down }.drawn(cx)?, 1.0))
}

/// The scale at which the parts' sheet is no more than an agent reads whole: 1 where it is at their true size.
fn fitting(cx: &mut HeadlessAppContext, parts: &[Part], down: bool) -> Result<f32, RenderError> {
    let most = f32::from(READ_WHOLE);
    let mut scale = 1.0;
    for _ in 0..FITTINGS {
        let measured = measured_sheet(parts, scale, down).measured(cx)?;
        let longest = f32::from(measured.width.max(measured.height)) * SCALE;
        if longest <= most {
            break;
        }
        scale *= most / longest;
    }
    Ok(scale)
}

/// The parts' sheet with empty rooms at `scale` of each picture's true size, for measuring without shrinking pictures.
fn measured_sheet(parts: &[Part], scale: f32, down: bool) -> Sheet {
    let shown = parts
        .iter()
        .map(|part| {
            let (width, height) = shrunk(part.image.dimensions(), scale);
            let scaled = |bounds: Bounds<Pixels>| bounds.map(|value| value * scale);
            Shown {
                label: part.label.clone(),
                picture: None,
                size: size(points(width), points(height)),
                marks: part.marks.iter().map(|mark| Mark { bounds: scaled(mark.bounds), ..mark.clone() }).collect(),
            }
        })
        .collect();
    Sheet { shown, down }
}

/// The parts' sheet with each picture shrunk to `scale` of its true size. Uses `DynamicImage::thumbnail_exact` so
/// resizing runs inside `image` (compiled optimized in dev builds) instead of monomorphizing unoptimized here.
fn drawn_sheet(parts: Vec<Part>, scale: f32, down: bool) -> Sheet {
    let shown = parts
        .into_iter()
        .map(|part| {
            let (width, height) = shrunk(part.image.dimensions(), scale);
            let resized = DynamicImage::ImageRgba8(part.image).thumbnail_exact(width, height).into_rgba8();
            let scaled = |bounds: Bounds<Pixels>| bounds.map(|value| value * scale);
            Shown {
                label: part.label,
                picture: Some(picture(resized)),
                size: size(points(width), points(height)),
                marks: part.marks.into_iter().map(|mark| Mark { bounds: scaled(mark.bounds), ..mark }).collect(),
            }
        })
        .collect();
    Sheet { shown, down }
}

/// A picture's size in pixels at `scale` of its true size, taken down to whole points, so it's drawn a pixel of it to
/// each of the sheet's, and never less than a point.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "a picture's pixels, well under f32's whole numbers, at a scale of at most 1"
)]
fn shrunk((width, height): (u32, u32), scale: f32) -> (u32, u32) {
    let of = |pixels: u32| ((pixels as f32 * scale / SCALE).floor().max(1.0) * SCALE) as u32;
    (of(width), of(height))
}

#[expect(clippy::cast_precision_loss, reason = "a picture's pixels, well under f32's whole numbers")]
fn points(pixels: u32) -> Pixels {
    px(pixels as f32 / SCALE)
}
