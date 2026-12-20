//! What an agent looks at in place of the whole board, which is too big a picture to read: one part where it is, the
//! whole board shrunk with its sections and questions marked, and parts side by side.

use gpui_kit::{Bounds, HeadlessAppContext, Pixels, point, px, size};
use image::{DynamicImage, RgbaImage};
use image_view::from_rgba;

use super::drawing::{PIECE, Rendered, SCALE, address, in_pieces, lay_out, whole};
use super::error::RenderError;
use super::laid::{Laid, measured_elements};
use super::placed::{PixelBox, placed};
use super::sheet::{Mark, Sheet, Shown};
use super::warnings::warnings;
use crate::id::Id;
use crate::model::{Address, Board, DrawnAt, Element, Node, drawn_at, elements};
use crate::outline::Checked;

/// How much of what's round a part `look` shows with it, in points, so the part is seen where it is.
const AROUND: f32 = 32.0;
/// The most pixels on a side of a picture an agent reads as it is. A bigger one is shrunk before the agent sees it, so
/// its words blur.
pub const READ_WHOLE: u16 = 2000;
/// A sheet is fitted to [`READ_WHOLE`] within this many layouts, since only its pictures shrink, not its words.
const FITTINGS: usize = 4;
/// At two pixels per point a shared image fits in 4 MiB before margins. Sharing a larger window can change
/// individual pixels in graphs and dialogs.
const GROUP_SIDE: Pixels = px(512.0);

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

/// A real component the board frames, as [`frames`] draws it.
pub struct Framed {
    pub id: Id,
    /// What it's drawn for, which its picture's folder is named by, since its ID says only what `each` drew it for.
    pub drawn_at: DrawnAt,
    pub image: RgbaImage,
}

/// Each real component the board frames, cut from where it is on the board at its true size, so it's as wide as the
/// board makes it, rather than as wide as it would be alone. One in another is drawn with it, so only the outermost is
/// cut.
pub fn frames(board: &Checked) -> Result<Vec<Framed>, RenderError> {
    let (mut cx, laid) = lay_out(board, None)?;
    let made = board.board();
    let mut cuts: Vec<Cut> = Vec::new();
    for each in elements(&made) {
        let Element::Node(Node::Component(component)) = each.element else { continue };
        // Each component comes just before everything it holds, so only the last cut can contain this one.
        if cuts.last().is_some_and(|cut| cut.at.holds(&each.address)) {
            continue;
        }
        let bounds = region(&made, &laid, &each.address, &component.id, 0.0)?;
        cuts.push(Cut { id: &component.id, at: each.address, bounds });
    }

    // Each window lays out the whole board again. Share it among consecutive components that fit.
    let mut drawn = Vec::with_capacity(cuts.len());
    let mut pending = cuts.as_slice();
    while let [first, rest @ ..] = pending {
        let mut area = first.bounds;
        let mut count = 1;
        for next in rest {
            let both = area.union(&next.bounds);
            if both.size.width > GROUP_SIDE || both.size.height > GROUP_SIDE {
                break;
            }
            area = both;
            count += 1;
        }
        let (group, remaining) = pending.split_at(count);
        pending = remaining;
        let image = in_pieces(&mut cx, board, &laid, None, area, PIECE)?;
        if count == 1 {
            drawn.push(first.framed(&made, image));
            continue;
        }
        let image = DynamicImage::ImageRgba8(image);
        for cut in group {
            let PixelBox { left, top, width, height } = PixelBox::shown(cut.bounds, area);
            let image = image.crop_imm(left, top, width, height).into_rgba8();
            drawn.push(cut.framed(&made, image));
        }
    }
    Ok(drawn)
}

struct Cut<'a> {
    id: &'a Id,
    at: Address,
    bounds: Bounds<Pixels>,
}

impl Cut<'_> {
    fn framed(&self, board: &Board, image: RgbaImage) -> Framed {
        Framed { id: self.id.clone(), drawn_at: drawn_at(board, &self.at), image }
    }
}

/// The element's box and `around` more on every side, in whole pixels of the picture, as far as the board goes. So an
/// element on a half point is cut where it is, rather than with a row of what's round it, and moving it by half a
/// point doesn't change its picture.
fn region(board: &Board, laid: &Laid, at: &Address, id: &Id, around: f32) -> Result<Bounds<Pixels>, RenderError> {
    let Some(bounds) = laid.bounds(at) else {
        let holders = measured_elements(board, laid);
        let drawn_by = holders.iter().rev().find(|(address, _, bounds)| address.holds(at) && bounds.is_some());
        let component = drawn_by.map_or_else(|| "a component".to_string(), |(_, label, _)| label.clone());
        return Err(RenderError::InAComponent { id: id.clone(), component });
    };
    let before = |edge: Pixels| px((f32::from(edge) * SCALE).floor() / SCALE);
    let after = |edge: Pixels| px((f32::from(edge) * SCALE).ceil() / SCALE);
    let (left, top) = (before(bounds.left() - px(around)), before(bounds.top() - px(around)));
    let (right, bottom) = (after(bounds.right() + px(around)), after(bounds.bottom() + px(around)));
    let drawn = laid.drawn;
    let (left, top) = (left.max(drawn.left()), top.max(drawn.top()));
    let (right, bottom) = (right.min(after(drawn.right())), bottom.min(after(drawn.bottom())));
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
    let shown = shown.map(|(shown, part)| Shown { picture: Some(from_rgba(part.image)), ..shown }).collect();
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
                picture: Some(from_rgba(resized)),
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
