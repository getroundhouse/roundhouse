use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Bounds, Context, ElementId, HeadlessAppContext, Pixels, Point, Size, point, px, size};
use image::RgbaImage;

use super::error::RenderError;
use super::icons::Icons;
use super::laid::Laid;
use super::placed::{Placed, placed};
use super::screens::{ages, cuts_fit, images};
use super::text_system::text_system;
use super::warnings::{Warning, warnings};
use crate::id::Id;
use crate::model::{Address, Board, DrawnAt, elements, find};
use crate::nearest::nearest;
use crate::outline::Checked;
use crate::view::{BoardView, DRAWN, Measured, Pins};

pub struct Rendered {
    pub image: RgbaImage,
    /// What's laid out but looks wrong in what the picture shows, such as a note's line across another part.
    pub warnings: Vec<Warning>,
    /// How big the picture is beside its true size, which is two pixels to a point: 1, or less for one shrunk so it's
    /// read whole.
    pub scale: f32,
    /// Each element with an ID that the picture shows, where it is in it.
    pub(super) placed: Vec<Placed>,
}

impl Rendered {
    /// The IDs of what the element the picture is of holds, each the outermost that has one, for a picture of one
    /// element, such as `look` makes.
    pub fn holds(&self) -> Vec<&Id> {
        let Some((of, held)) = self.placed.split_first() else { return Vec::new() };
        let inner = |each: &Placed| held.iter().any(|other| other != each && other.address.holds(&each.address));
        held.iter().filter(|each| of.address.holds(&each.address) && !inner(each)).map(|each| &each.id).collect()
    }

    /// The width and height in pixels of the element with `id` in this picture, if laid out inside it.
    pub fn size_of(&self, id: &Id) -> Option<(u32, u32)> {
        self.placed.iter().find(|each| &each.id == id).map(|each| (each.pixels.width, each.pixels.height))
    }
}

/// Pixels to a point, as the gallery's pictures are.
pub(super) const SCALE: f32 = 2.0;
/// What a board is laid out in before it's drawn, wider than most boards, so nothing in it wraps for want of room. A
/// board drawn a piece at a time is drawn in windows this wide, so each is laid out as it was measured.
const MEASURING: Size<Pixels> = Size { width: px(4096.0), height: px(1024.0) };
/// The widest and tallest piece a board is drawn in, well inside the largest picture the GPU draws at two pixels to a
/// point, 16,384 pixels.
pub(super) const PIECE: f32 = 4096.0;
/// Drawn round each piece and thrown away, so nothing kept is at a window's edge.
const MARGIN: f32 = 64.0;
/// The widest and tallest board drawn, in points. A picture this big is 32,768 pixels on a side, which is 4 GB.
const LARGEST: f32 = 16_384.0;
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
    let image = whole(&mut cx, board, &laid, only, piece)?;
    let made = board.board();
    let within: Vec<Address> = only.and_then(|id| find(&made, id)).map(|walked| walked.address).into_iter().collect();
    let placed = placed(&made, &laid, laid.drawn);
    Ok(Rendered { image, warnings: warnings(&made, &laid, &within), scale: 1.0, placed })
}

/// All of what's laid out, at its true size: in one window where it fits a piece, and a piece at a time where it
/// doesn't.
pub(super) fn whole(
    cx: &mut HeadlessAppContext,
    board: &Checked,
    laid: &Laid,
    only: Option<&Id>,
    piece: f32,
) -> Result<RgbaImage, RenderError> {
    let drawn = laid.drawn.size;
    if drawn.width > px(LARGEST) || drawn.height > px(LARGEST) {
        return Err(RenderError::TooBig { width: f32::from(drawn.width), height: f32::from(drawn.height) });
    }
    let whole = Bounds::new(laid.drawn.origin, size(drawn.width.ceil(), drawn.height.ceil()));
    if drawn.width > px(piece) || drawn.height > px(piece) {
        return in_pieces(cx, board, laid, only, whole, piece);
    }
    let (board, pins, only) = (board.clone(), laid.pins.clone(), only.cloned());
    let picture = headless::draw(cx, whole.size, move |_| BoardView::new(board, pins, only))?;
    if picture.settled { Ok(picture.image) } else { Err(RenderError::Unsettled) }
}

/// The board as a tree of its elements, or of the element with the ID `only` and what it holds: a line for each, with
/// what it is, its ID and its box in points from the board's top left, and under it what looks wrong with it.
pub fn outlined(board: &Checked, only: Option<&Id>) -> Result<String, RenderError> {
    let (_, laid) = lay_out(board, None)?;
    let made = board.board();
    let only = only.map(|id| address(&made, id)).transpose()?;
    Ok(super::outlined::outlined(&made, &laid, only.as_ref()))
}

/// How long ago the gallery drew each picture the board shows that it draws only when asked, a window or a screen from
/// a build, oldest first. Each is named as it's said, such as `request-failed's window`.
pub(crate) fn drawn_ago(board: &Checked) -> Vec<(String, Duration)> {
    ages(&board.board(), board.screens())
}

/// Where the element with the ID `id` is in the board's tree.
pub(super) fn address(board: &Board, id: &Id) -> Result<Address, RenderError> {
    find(board, id).map(|walked| walked.address).ok_or_else(|| {
        let all = elements(board);
        let ids = all.iter().filter_map(|walked| walked.element.id()).map(Id::as_str);
        RenderError::NoSuchElement { id: id.clone(), nearest: nearest(id.as_str(), ids) }
    })
}

/// What's inside `region` of the laid-out board, which is in whole pixels of the window it was laid out in. It's drawn
/// a piece at a time, each in a window `MARGIN` bigger all round, with the board moved so the piece is inside the
/// margin, and only the piece kept. Text drawn at a window's very edge isn't set quite as it is inside one, so no piece
/// is cut at its window's edge.
pub(super) fn in_pieces(
    cx: &mut HeadlessAppContext,
    board: &Checked,
    laid: &Laid,
    only: Option<&Id>,
    region: Bounds<Pixels>,
    piece: f32,
) -> Result<RgbaImage, RenderError> {
    let (across, down) = (f32::from(region.size.width), f32::from(region.size.height));
    let mut image = RgbaImage::new(whole_pixels(across), whole_pixels(down));
    let margin = whole_pixels(MARGIN);
    let mut top = 0.0;
    while top < down {
        let tall = piece.min(down - top);
        let mut left = 0.0;
        while left < across {
            let wide = piece.min(across - left);
            let from = region.origin + point(px(left - MARGIN), px(top - MARGIN));
            let window = size(px(wide + 2.0 * MARGIN), px(tall + 2.0 * MARGIN));
            let picture = headless::draw(cx, window, view(board, laid, only, from))?;
            if !picture.settled {
                return Err(RenderError::Unsettled);
            }
            copy_piece(
                &mut image,
                &picture.image,
                margin,
                whole_pixels(left),
                whole_pixels(top),
                whole_pixels(wide),
                whole_pixels(tall),
            );
            left += piece;
        }
        top += piece;
    }
    Ok(image)
}

/// Copies the `width` × `height` rectangle at `(margin, margin)` in `piece` into `whole` at `(left, top)` row by row.
fn copy_piece(whole: &mut RgbaImage, piece: &RgbaImage, margin: u32, left: u32, top: u32, width: u32, height: u32) {
    let dst_stride = whole.width() as usize * 4;
    let src_stride = piece.width() as usize * 4;
    let row_bytes = width as usize * 4;
    let src_x = margin as usize * 4;
    let dst_x = left as usize * 4;
    let src = piece.as_raw();
    let dst: &mut [u8] = whole.as_mut();
    for row in 0..height as usize {
        let src_start = (margin as usize + row) * src_stride + src_x;
        let dst_start = (top as usize + row) * dst_stride + dst_x;
        dst[dst_start..dst_start + row_bytes].copy_from_slice(&src[src_start..src_start + row_bytes]);
    }
}

/// The board with the window's top left at `from` on it, laid out as it was measured.
fn view(
    board: &Checked,
    laid: &Laid,
    only: Option<&Id>,
    from: Point<Pixels>,
) -> impl FnOnce(&mut Context<BoardView>) -> BoardView + 'static {
    let (board, pins, only, drawn) = (board.clone(), laid.pins.clone(), only.cloned(), laid.drawn.size);
    move |_| BoardView::new(board, pins, only).from(from, drawn)
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "whole pixels inside a board's picture")]
pub(super) fn whole_pixels(points: f32) -> u32 {
    (points * SCALE).round() as u32
}

/// Lays the board out until its notes stay where they are, measuring every element.
pub(super) fn lay_out(board: &Checked, only: Option<&Id>) -> Result<(HeadlessAppContext, Laid), RenderError> {
    let made = board.board();
    let alone = only.map(|id| address(&made, id)).transpose()?;
    // Code is coloured as the app colours it once this is loaded, which the app does as it starts.
    look::preload_highlighting();
    // A part for another reach or input is drawn for it where it's drawn, with `each`.
    let at = look::Combination { reach: DrawnAt::BOARD.reach, input: DrawnAt::BOARD.input };
    let mut cx = headless::app(at, &text_system()?, Icons);
    let shown = images(&made, board.screens(), alone.as_ref())?;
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
        let settled_first_pass = pins.placed.is_none() && !placement.affects_layout(drawn.size);
        if pins.placed.as_ref() == Some(&placement) || settled_first_pass || passes > LAYOUTS {
            if settled_first_pass {
                pins.placed = Some(placement);
            }
            return Ok((cx, Laid { drawn, measured, pins }));
        }
        pins.placed = Some(placement);
    }
}
