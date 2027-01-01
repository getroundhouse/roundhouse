use gpui_kit::{RenderImage, px};
use image::{DynamicImage, Frame, Rgba, RgbaImage};
use proptest::prelude::{ProptestConfig as Config, prop_assert, proptest};
use proptest::test_runner::RngSeed;

use super::drawing::{Picture, edge};
use super::size::PixelSize;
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
fn a_frame_for_gpui_puts_blue_first_and_preserves_alpha() {
    let pixels = RgbaImage::from_raw(2, 1, vec![1, 2, 3, 0, 4, 5, 6, 127]).unwrap();

    let picture = super::from_rgba(pixels);

    assert_eq!(picture.as_bytes(0).unwrap(), [3, 2, 1, 0, 6, 5, 4, 127]);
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

fn read_back(tiles: Tiled, width: u32, height: u32) -> RgbaImage {
    let mut read = RgbaImage::new(width, height);
    let picture = Picture::Tiles(tiles);
    for origin in PixelSize::new(width, height).tiles() {
        let (left, top) = origin.position();
        image::imageops::replace(&mut read, &picture.tile(origin).unwrap(), left.into(), top.into());
    }
    read
}

/// What comparing two images reads is what was decoded, whatever the tiles it was cut into.
#[test]
fn the_pixels_read_back_are_the_images_own_across_partial_tiles() {
    let (width, height) = (TILE + 7, TILE + 3);
    let expected = image(width, height);
    let read = read_back(tiled(width, height), width, height);
    assert!(read == expected);
}

/// Start with an even grid, then an odd one. Check every level against cropping and resizing the whole image.
#[test]
fn the_tiles_match_the_whole_image_at_every_size_including_alpha() {
    let mut pixels = image(TILE + 6, 18);
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        pixel[3] = u8::try_from((x * y) % 256).unwrap();
    }
    let rgba = DynamicImage::ImageRgba8(pixels);
    let rgb = DynamicImage::ImageRgb8(rgba.to_rgb8());
    let grey = DynamicImage::ImageLuma16(rgba.to_luma16());

    for mut whole in [rgb, rgba, grey] {
        let cut = Tiled::cut(whole.clone());
        for level in cut.levels() {
            assert_eq!((level.width, level.height), (whole.width(), whole.height()));
            for tile in &level.tiles {
                let width = TILE.min(whole.width() - tile.left);
                let height = TILE.min(whole.height() - tile.top);
                let mut expected = whole.crop_imm(tile.left, tile.top, width, height).into_rgba8();
                for pixel in expected.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                assert!(
                    tile.picture.as_bytes(0).unwrap() == expected.as_raw(),
                    "at {} × {}",
                    level.width,
                    level.height
                );
            }
            whole = whole.thumbnail_exact(level.width.div_ceil(2), level.height.div_ceil(2));
        }
    }
}

#[test]
fn a_picture_gpui_already_holds_reads_the_same_whole_or_cut() {
    let (width, height) = (TILE + 7, 300);
    let expected = image(width, height);
    let mut held = expected.clone();
    for pixel in held.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let picture = RenderImage::new(vec![Frame::new(held)]);
    let cut = Tiled::cut_drawn(&picture).unwrap();
    let whole = Tiled::whole(picture.into());

    assert!(read_back(cut, width, height) == expected);
    assert!(read_back(whole, width, height) == expected);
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

#[gpui_kit::test]
fn a_png_of_an_image_is_what_it_shows_whatever_kind_it_was(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{Image, ImageFormat};

    let renderer = cx.update(|cx| cx.svg_renderer());
    let read = |png: Vec<u8>| image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap().into_rgba8();

    let mut webp = std::io::Cursor::new(Vec::new());
    image(20, 10).write_to(&mut webp, image::ImageFormat::WebP).unwrap();
    let webp = Image::from_bytes(ImageFormat::Webp, webp.into_inner());
    assert_eq!(read(super::png(&webp, None, renderer.clone()).unwrap()), image(20, 10));

    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
        <rect width="10" height="10" fill="#c33"/></svg>"##;
    let svg = Image::from_bytes(ImageFormat::Svg, svg.to_vec());
    let drawn = read(super::png(&svg, None, renderer.clone()).unwrap());
    assert_eq!(drawn.dimensions(), (40, 20), "as sharp as a 2× screen shows it");
    assert_eq!((drawn.get_pixel(4, 4).0, drawn.get_pixel(30, 4).0[3]), ([0xcc, 0x33, 0x33, 255], 0));
    let grounded = read(super::png(&svg, Some(gpui_kit::blue()), renderer).unwrap());
    assert_eq!(grounded.get_pixel(4, 4), drawn.get_pixel(4, 4));
    assert_eq!(grounded.get_pixel(30, 4).0, [0, 0, 255, 255], "what it's drawn on shows where it's clear");
}
