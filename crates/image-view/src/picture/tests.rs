use gpui_kit::{RenderImage, px};
use image::{DynamicImage, Frame, Rgba, RgbaImage};
use proptest::prelude::{ProptestConfig as Config, prop_assert, proptest};
use proptest::test_runner::RngSeed;

use super::drawing::edge;
use super::tiled::{TILE, Tile, Tiled};

/// Each pixel's colour is made from where it is, so one in the wrong place shows.
fn image(width: u32, height: u32) -> RgbaImage {
    let byte = |value: u32| u8::try_from(value % 251).unwrap();
    RgbaImage::from_fn(width, height, |x, y| Rgba([byte(x), byte(y), byte(x + y), 255]))
}

fn tiled(width: u32, height: u32) -> Tiled {
    Tiled::cut(DynamicImage::ImageRgba8(image(width, height)))
}

/// A level's size, and each of its tiles' left, top, width and height.
type Cut = ((u32, u32), Vec<[u32; 4]>);

/// From the image's own size down.
fn levels(cut: &Tiled) -> Vec<Cut> {
    let placed = |tile: &Tile| {
        let drawn = tile.picture.size(0);
        [tile.left, tile.top, u32::try_from(drawn.width.0).unwrap(), u32::try_from(drawn.height.0).unwrap()]
    };
    cut.levels().iter().map(|level| ((level.width, level.height), level.tiles.iter().map(placed).collect())).collect()
}

#[test]
fn a_small_image_is_one_tile_at_its_own_size() {
    assert_eq!(levels(&tiled(200, 120)), [((200, 120), vec![[0, 0, 200, 120]])]);
}

#[test]
fn an_image_is_kept_at_each_halving_down_to_one_too_small_to_halve() {
    let sizes: Vec<(u32, u32)> = levels(&tiled(900, 301)).into_iter().map(|(size, _)| size).collect();

    assert_eq!(sizes, [(900, 301), (450, 151), (225, 76)], "an odd side rounds up, so none of it is lost");
}

#[test]
fn an_image_bigger_than_a_tile_is_cut_into_tiles_that_cover_it_once() {
    let cut = levels(&tiled(TILE + 300, 2 * TILE + 1));

    let rows = [(0, TILE), (TILE, TILE), (2 * TILE, 1)];
    let expected: Vec<_> =
        rows.into_iter().flat_map(|(top, height)| [[0, top, TILE, height], [TILE, top, 300, height]]).collect();
    assert_eq!(cut[0], ((TILE + 300, 2 * TILE + 1), expected));
}

#[test]
fn a_level_is_drawn_once_it_has_a_pixel_for_each_of_the_screens() {
    let tiled = tiled(1000, 600);
    let drawn = |across: f32| tiled.level_for((across, across * 0.6)).map(|level| level.width);

    assert_eq!(drawn(1000.0), Some(1000), "at its own size");
    assert_eq!(drawn(2000.0), Some(1000), "and bigger, since there's nothing bigger to draw from");
    assert_eq!(drawn(501.0), Some(1000), "a little over half");
    assert_eq!(drawn(500.0), Some(500), "at half, which the level at half draws pixel for pixel");
    assert_eq!(drawn(250.0), Some(250));
    assert_eq!(drawn(10.0), Some(250), "the smallest kept");
}

/// What comparing two images reads is what was decoded, whatever the tiles it was cut into.
#[test]
fn the_pixels_read_back_are_the_images_own_with_red_and_blue_swapped_as_gpui_draws_them() {
    let (width, height) = (TILE + 7, TILE + 3);
    let mut expected = image(width, height);
    for pixel in expected.pixels_mut() {
        pixel.0.swap(0, 2);
    }

    let read = tiled(width, height).pixels().unwrap();
    assert_eq!(read.dimensions(), expected.dimensions());
    assert_eq!(read.enumerate_pixels().zip(expected.pixels()).find(|((_, _, read), was)| read != was), None);
}

/// A picture GPUI holds is in its order of channels already, so cutting it swaps none of them.
#[test]
fn a_picture_gpui_already_holds_is_cut_with_each_colour_where_it_was() {
    let (width, height) = (TILE + 7, 300);
    let mut held = image(width, height);
    for pixel in held.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let picture = RenderImage::new(vec![Frame::new(held.clone())]);

    let read = Tiled::cut_drawn(&picture).unwrap().pixels().unwrap();

    assert_eq!(read.dimensions(), held.dimensions());
    assert_eq!(read.enumerate_pixels().zip(held.pixels()).find(|((_, _, read), was)| read != was), None);
}

#[test]
fn a_level_at_its_own_size_has_each_tile_on_the_screens_pixels() {
    // At two pixels to a point, 3000 pixels across 1500 points, starting half a point in.
    let at = |pixel: u32| edge(pixel, 3000, px(10.5), px(1500.0), 2.0);

    assert_eq!([at(0), at(1024), at(2048), at(3000)], [px(10.5), px(522.5), px(1034.5), px(1510.5)]);
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    /// An edge between two tiles is drawn on a whole pixel of the screen, and never before the edge before it, so
    /// tiles neither overlap nor leave a gap at any zoom.
    #[test]
    fn tiles_edges_fall_on_the_screens_pixels_in_order(
        side in 1_u32..40_000,
        from in -30_000_i32..30_000,
        length in 1_u32..200_000,
        scale in proptest::sample::select(vec![1_f32, 1.25, 1.5, 2., 3.]),
    ) {
        #[expect(clippy::cast_precision_loss, reason = "tenths of a point, within a window")]
        let (from, length) = (px(from as f32 / 10.), px(length as f32 / 10.));
        let edges: Vec<f32> =
            (0..=side).step_by(TILE as usize).chain([side]).map(|at| f32::from(edge(at, side, from, length, scale)) * scale).collect();

        for pair in edges.windows(2) {
            prop_assert!((pair[0] - pair[0].round()).abs() < 0.01, "{} isn't a whole pixel", pair[0]);
            prop_assert!(pair[0] <= pair[1], "{} comes before {}", pair[1], pair[0]);
        }
    }
}
