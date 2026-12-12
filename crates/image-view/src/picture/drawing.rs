//! Each window that draws an image keeps a copy of what it drew on the GPU until that's let go of.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Corners, Div, IntoElement, ParentElement as _, Pixels, Styled, Window,
    canvas, checkerboard, div, point, px, size,
};
use image::RgbaImage;
use look::pixels;

use super::frames::{first_frame, frame_now};
use super::size::{PixelSize, fit};
use super::svg::{Drawing, Ground};
use super::tiled::{Level, Tile, Tiled};

const SQUARE: f32 = 8.0;

#[derive(Clone)]
pub enum Picture {
    Tiles(Tiled),
    Drawing(Drawing),
}

impl Picture {
    pub fn framed(self, size: PixelSize, scale: f32, cx: &App) -> Div {
        let ground = match &self {
            Self::Tiles(_) => Ground::Transparent,
            Self::Drawing(drawing) => drawing.ground,
        };
        let frame = div().relative().w(px(pixels(size.width) * scale)).h(px(pixels(size.height) * scale));
        let frame = match ground {
            Ground::Pane => frame.bg(look::colors(cx).pane),
            Ground::Transparent => frame.child(checkered(cx)),
        };
        frame.child(self.element().absolute().top_0().left_0().size_full())
    }

    /// The picture alone, for a column that supplies its own background.
    pub fn element(self) -> impl IntoElement + Styled {
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| match &self {
                Self::Tiles(tiles) => tiles.paint(bounds, window, cx),
                Self::Drawing(drawing) => drawing.paint(bounds, window, cx),
            },
        )
    }

    /// In GPUI's channel order. Redrawing at the declared size keeps a comparison independent of the screen.
    pub fn pixels(&self) -> Option<RgbaImage> {
        match self {
            Self::Tiles(tiles) => tiles.pixels(),
            Self::Drawing(drawing) => first_frame(drawing.at_own_size()?.as_ref()),
        }
    }

    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tiles(a), Self::Tiles(b)) => a.is(b),
            (Self::Drawing(a), Self::Drawing(b)) => a.preview().id == b.preview().id,
            (Self::Tiles(_), Self::Drawing(_)) | (Self::Drawing(_), Self::Tiles(_)) => false,
        }
    }

    pub fn release(&self, cx: &mut App) {
        match self {
            Self::Tiles(tiles) => tiles.release(cx),
            Self::Drawing(drawing) => {
                let preview = drawing.preview().clone();
                cx.defer(move |cx| cx.drop_image(preview, None));
            }
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn pictures(&self) -> Vec<std::sync::Arc<gpui_kit::RenderImage>> {
        match self {
            Self::Tiles(tiles) => tiles.pictures(),
            Self::Drawing(drawing) => vec![drawing.preview().clone()],
        }
    }
}

impl Tiled {
    /// Fills `bounds` with the image, from the tiles of it in sight, at the level that suits how big it's drawn.
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let scale = window.scale_factor();
        let device_pixels = (f32::from(bounds.size.width) * scale, f32::from(bounds.size.height) * scale);
        let Some(level) = self.level_for(device_pixels) else { return };
        let in_sight = window.content_mask().bounds.intersect(&bounds);
        let mut drawn = Vec::new();
        for (index, tile) in level.tiles.iter().enumerate() {
            let place = level.place(tile, bounds, scale);
            if !place.intersects(&in_sight) {
                continue;
            }
            let frame = frame_now(&tile.picture, window, cx);
            if window.paint_image(place, place, Corners::default(), tile.picture.clone(), frame, false).is_ok() {
                drawn.push(index);
            }
        }
        self.keep_only(level, &drawn, window);
    }
}

impl Level {
    /// Where `tile` goes with the whole level drawn across `bounds`.
    fn place(&self, tile: &Tile, bounds: Bounds<Pixels>, scale: f32) -> Bounds<Pixels> {
        let drawn = tile.picture.size(0);
        let side = |side: i32| u32::try_from(side).unwrap_or_default();
        let across = |at: u32| edge(at, self.width, bounds.origin.x, bounds.size.width, scale);
        let down = |at: u32| edge(at, self.height, bounds.origin.y, bounds.size.height, scale);
        let (left, top) = (across(tile.left), down(tile.top));
        let (right, bottom) = (across(tile.left + side(drawn.width.0)), down(tile.top + side(drawn.height.0)));
        Bounds::from_corners(point(left, top), point(right, bottom))
    }
}

/// Where pixel `at` of a level's `side` starts, with the side drawn from `from` for `length`. It's on a whole pixel of
/// the screen, and worked out the same for the tile that ends there as for the one that starts there. So two tiles meet
/// with no gap and no overlap, and a level drawn at its own size has each of its pixels on one of the screen's.
pub(super) fn edge(at: u32, side: u32, from: Pixels, length: Pixels, scale: f32) -> Pixels {
    let on_screen = (f32::from(from) + f32::from(length) * pixels(at) / pixels(side.max(1))) * scale;
    px(on_screen.round() / scale)
}

fn checkered(cx: &App) -> Div {
    let colors = look::colors(cx);
    div().size_full().bg(colors.inset).child(div().size_full().bg(checkerboard(colors.edge, SQUARE)))
}

/// Puts an edge around `drawn`, so an image shows where it ends even when its own colour at its sides is the pane's.
pub fn edged(drawn: Div, cx: &App) -> Div {
    div().flex_none().border(look::EDGE).border_color(look::colors(cx).edge).child(drawn)
}

/// Down: across, it's always in the middle.
#[derive(Clone, Copy)]
pub enum Placed {
    Top,
    Middle,
}

/// Never bigger than `size`. Fitting takes the room's size, which layout alone can't give, so it's laid out once
/// that's known, and the element itself takes no room.
pub fn fitted(
    size: PixelSize,
    placed: Placed,
    draw: impl FnOnce(f32, &App) -> Div + 'static,
) -> impl IntoElement + Styled {
    fitted_over(size, px(0.0), placed, draw)
}

/// Less `below` at its foot for what's drawn under them at its own size, such as a video's bar.
pub fn fitted_over(
    image: PixelSize,
    below: Pixels,
    placed: Placed,
    draw: impl FnOnce(f32, &App) -> Div + 'static,
) -> impl IntoElement + Styled {
    canvas(
        move |bounds, window, cx| {
            let row = h_flex().size_full().justify_center();
            let row = match placed {
                Placed::Top => row.items_start(),
                Placed::Middle => row.items_center(),
            };
            let room = size(bounds.size.width, (bounds.size.height - below).max(px(0.0)));
            let mut element: AnyElement = row.child(draw(fit(image, room), cx)).into_any_element();
            element.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
            element
        },
        |_, mut element, window, cx| element.paint(window, cx),
    )
}
