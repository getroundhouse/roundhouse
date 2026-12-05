use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, HeadlessAppContext, Pixels, Point, Size, point, px, size};
use image::{RgbaImage, imageops};

use super::error::RenderError;
use super::icons::Icons;
use super::laid::{Laid, inspected, warnings};
use super::screens::{cuts_fit, images};
use super::text_system::text_system;
use crate::id::Id;
use crate::model::find;
use crate::outline::Checked;
use crate::view::{BoardView, DRAWN, Measured, Pins};

pub struct Rendered {
    pub image: RgbaImage,
    /// What's laid out but looks wrong, such as a note's line across another part, a sentence for each.
    pub warnings: Vec<String>,
}

/// Pixels to a point, as the gallery's pictures are.
const SCALE: f32 = 2.;
/// What a board is laid out in before it's drawn, wider than most boards, so nothing in it wraps for want of room. A
/// board drawn a piece at a time is drawn in windows this wide, so each is laid out as it was measured.
const MEASURING: Size<Pixels> = Size { width: px(4096.), height: px(1024.) };
/// The widest and tallest piece a board is drawn in, well inside the largest picture the GPU draws at two pixels to a
/// point, 16,384 pixels.
const PIECE: f32 = 4096.;
/// Drawn round each piece and thrown away, so nothing kept is at a window's edge.
const MARGIN: f32 = 64.;
/// The widest and tallest board drawn, in points. A picture this big is 32,768 pixels on a side, which is 4 GB.
const LARGEST: f32 = 16_384.;
/// Laying it out again places each note by where the last layout put what it's pinned to, so it's settled within a
/// few.
const LAYOUTS: usize = 4;

/// The board, or its element with the ID `only`, drawn alone at its own size.
pub fn render(board: &Checked, only: Option<&Id>) -> Result<Rendered, RenderError> {
    render_in_pieces(board, only, PIECE)
}

/// As [`render`], drawing a board wider or taller than `piece` points a piece at a time and joining the pieces. A test
/// gives it small pieces, to see that they join without a seam.
pub fn render_in_pieces(board: &Checked, only: Option<&Id>, piece: f32) -> Result<Rendered, RenderError> {
    let (mut cx, laid) = lay_out(board, only)?;
    let drawn = laid.drawn.size;
    if drawn.width > px(LARGEST) || drawn.height > px(LARGEST) {
        return Err(RenderError::TooBig { width: f32::from(drawn.width), height: f32::from(drawn.height) });
    }
    let view = |from| {
        let (board, pins, only) = (board.clone(), laid.pins.clone(), only.cloned());
        move |_: &mut Context<BoardView>| BoardView::new(board, pins, only).from(from, drawn)
    };
    let image = if drawn.width <= px(piece) && drawn.height <= px(piece) {
        let (board, pins, only) = (board.clone(), laid.pins.clone(), only.cloned());
        let whole = size(drawn.width.ceil(), drawn.height.ceil());
        let picture = headless::draw(&mut cx, whole, move |_| BoardView::new(board, pins, only))?;
        if !picture.settled {
            return Err(RenderError::Unsettled);
        }
        picture.image
    } else {
        in_pieces(&mut cx, drawn, piece, view)?
    };
    Ok(Rendered { image, warnings: warnings(&board.board(), &laid, only) })
}

/// Each element of the board, or of the element with the ID `only` and what it holds, with its box in points from the
/// board's top left, and what looks wrong in its layout, as plain text.
pub fn inspect(board: &Checked, only: Option<&Id>) -> Result<String, RenderError> {
    let (_, laid) = lay_out(board, None)?;
    let board = board.board();
    if let Some(id) = only
        && find(&board, id).is_none()
    {
        return Err(RenderError::NoSuchElement(id.clone()));
    }
    Ok(inspected(&board, &laid, only))
}

/// Each piece drawn in a window `piece` points on a side and `MARGIN` more all round, with the board moved so the piece
/// is inside the margin, and only the piece kept. Text drawn at a window's very edge isn't set quite as it is inside
/// one, so no piece is cut at its window's edge.
fn in_pieces<F: FnOnce(&mut Context<BoardView>) -> BoardView + 'static>(
    cx: &mut HeadlessAppContext,
    drawn: Size<Pixels>,
    piece: f32,
    view: impl Fn(Point<Pixels>) -> F,
) -> Result<RgbaImage, RenderError> {
    let pixels = |points: Pixels| whole_pixels(f32::from(points.ceil()));
    let mut image = RgbaImage::new(pixels(drawn.width), pixels(drawn.height));
    let window = size(px(piece + 2. * MARGIN), px(piece + 2. * MARGIN));
    let (margin, whole) = (whole_pixels(MARGIN), whole_pixels(piece));
    let mut top = 0.;
    while top < f32::from(drawn.height) {
        let mut left = 0.;
        while left < f32::from(drawn.width) {
            let picture = headless::draw(cx, window, view(point(px(left - MARGIN), px(top - MARGIN))))?;
            if !picture.settled {
                return Err(RenderError::Unsettled);
            }
            let (x, y) = (whole_pixels(left), whole_pixels(top));
            let (width, height) = (whole.min(image.width() - x), whole.min(image.height() - y));
            let cut = imageops::crop_imm(&picture.image, margin, margin, width, height).to_image();
            imageops::replace(&mut image, &cut, x.into(), y.into());
            left += piece;
        }
        top += piece;
    }
    Ok(image)
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "whole points inside a board's picture")]
fn whole_pixels(points: f32) -> u32 {
    (points * SCALE).round() as u32
}

/// Lays the board out until its notes stay where they are, measuring every element.
fn lay_out(board: &Checked, only: Option<&Id>) -> Result<(HeadlessAppContext, Laid), RenderError> {
    let made = board.board();
    if let Some(id) = only
        && find(&made, id).is_none()
    {
        return Err(RenderError::NoSuchElement(id.clone()));
    }
    let mut cx = headless::app(&text_system()?, Icons);
    let shown = images(&made, board.screens())?;
    cx.update(|cx| {
        look::hold_still(0, cx);
        cx.set_global(shown.clone());
    });
    let mut pins = Pins::of(&made);
    let mut passes = 0;
    loop {
        cx.update(|cx| cx.set_global(Measured::default()));
        let (board, placed, alone) = (board.clone(), pins.clone(), only.cloned());
        let (drawn, scale) = headless::measure(
            &mut cx,
            MEASURING,
            move |_: &mut Context<BoardView>| BoardView::new(board, placed, alone),
            |window| {
                (window.try_find(ElementId::Name(DRAWN.into())).map(|found| found.bounds()), window.scale_factor())
            },
        )?;
        let drawn = drawn.ok_or(RenderError::NotLaidOut)?;
        cuts_fit(&made, &shown, scale)?;
        let measured = cx.update(|cx| cx.global::<Measured>().clone());
        let placement = pins.place(&measured);
        passes += 1;
        if pins.placed.as_ref() == Some(&placement) || passes > LAYOUTS {
            return Ok((cx, Laid { drawn, measured, pins }));
        }
        pins.placed = Some(placement);
    }
}
