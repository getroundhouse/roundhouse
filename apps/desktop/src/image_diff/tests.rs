use std::io::Cursor;
use std::sync::Arc;

use client_core::ClientError;
use gpui_kit::SvgRenderer;
use image::Rgba;
use image_view::PixelSize;
use protocol::attachment::{AttachmentBytes, MediaType, describe_size};
use protocol::model::FileContents;

use super::difference::{Difference, Place};
use super::{Side, side};
use crate::file_view::hash;

fn png(width: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(width, 4, image::Rgba([200, 30, 30, 255]));
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn image(data: &[u8]) -> FileContents {
    FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(data.to_vec()), version: None }
}

/// 40 by 30, white, with a black square 4 pixels wide whose top left is at `x`.
fn drawing(x: u32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30">
             <rect width="40" height="30" fill="white"/>
             <rect x="{x}" y="10" width="4" height="4" fill="black"/>
           </svg>"#
    )
}

fn drawn(svg: &str) -> Side {
    let text = FileContents::Text { text: svg.to_string(), version: None };
    side(Ok(text), None, Some(SvgRenderer::new(Arc::new(())))).unwrap()
}

/// An image the diff reads again each turn isn't decoded again, and stays as it's drawn, unless it changed.
#[test]
fn an_image_read_again_is_left_as_it_is_unless_it_changed() {
    let (shown, changed) = (png(6), png(8));

    assert!(side(Ok(image(&shown)), Some(hash(&shown)), None).is_none(), "the same bytes again");
    let Some(Side::Image(read)) = side(Ok(image(&changed)), Some(hash(&shown)), None) else { panic!("it changed") };
    assert_eq!((read.size.width, read.hash), (8, hash(&changed)));
    assert!(side(Err(ClientError::Disconnected), None, None).is_none(), "lost with the connection");
}

/// The worker sends an SVG as its text, which only an SVG's diff draws.
#[test]
fn an_svg_is_drawn_at_the_size_it_says_and_other_text_isnt() {
    let svg = drawing(10);

    let Side::Image(picture) = drawn(&svg) else { panic!("drawn") };

    assert_eq!(picture.describe(), format!("SVG · 40 × 30 · {}", describe_size(svg.len() as u64)));
    let Side::Other(why) = drawn("not a drawing") else { panic!("not drawn") };
    assert_eq!(why, "This image couldn't be read");
    let text = FileContents::Text { text: svg.clone(), version: None };
    let Some(Side::Other(why)) = side(Ok(text), None, None) else { panic!("text") };
    assert_eq!(why, "This file is text, not an image");
}

/// Compared at the drawing's size, so a square that moved is where it is, at the size it says.
#[test]
fn a_shape_that_moved_in_an_svg_is_where_it_moved() {
    let (Side::Image(before), Side::Image(after)) = (drawn(&drawing(10)), drawn(&drawing(20))) else { panic!() };
    let colour = Rgba([230, 190, 60, 255]);

    let same = Difference::between(&before, &before, colour, || true).unwrap();
    let moved = Difference::between(&before, &after, colour, || true).unwrap();

    assert_eq!((same.changed, same.size), (0, PixelSize::new(40, 30)));
    assert_eq!(moved.places, [Place { x: 10, y: 10, width: 14, height: 4 }]);
}

#[test]
fn a_wide_svg_counts_each_pixel_once_and_joins_a_change_across_tiles() {
    let wide = |width: u32, shapes: &str| {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="4">{shapes}</svg>"#);
        let Side::Image(image) = drawn(&svg) else { panic!("drawn") };
        image
    };
    let before = wide(16_000, "");
    let after = wide(
        16_003,
        r#"<rect x="8191" y="1" width="2" height="1"/>
        <rect x="15999" y="3" width="1" height="1"/>
        <rect x="16000" width="3" height="4"/>"#,
    );

    let diff = Difference::between(&before, &after, Rgba([230, 190, 60, 255]), || true).unwrap();

    assert_eq!(diff.changed, 3);
    assert_eq!(diff.size, PixelSize::new(16_003, 4));
    assert_eq!(
        diff.places,
        [Place { x: 8191, y: 1, width: 2, height: 1 }, Place { x: 15_999, y: 3, width: 1, height: 1 },]
    );
    assert_eq!(diff.uncovered, [Place { x: 16_000, y: 0, width: 3, height: 4 }]);
}

#[test]
fn a_change_across_four_tiles_is_counted_once_and_outlined_as_one() {
    let square = |shape: &str| {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="2048" height="2048">{shape}</svg>"#);
        let Side::Image(image) = drawn(&svg) else { panic!("drawn") };
        image
    };
    let before = square("");
    let after = square(r#"<rect x="1023" y="1023" width="2" height="2"/>"#);

    let diff = Difference::between(&before, &after, Rgba([230, 190, 60, 255]), || true).unwrap();

    assert_eq!(diff.changed, 4);
    assert_eq!(diff.places, [Place { x: 1023, y: 1023, width: 2, height: 2 }]);
}

#[test]
fn a_comparison_can_stop_after_one_tile_without_returning_a_partial_count() {
    let Some(Side::Image(before)) = side(Ok(image(&png(3000))), None, None) else { panic!("image") };
    let Some(Side::Image(after)) = side(Ok(image(&png(2000))), None, None) else { panic!("image") };
    let mut tiles = 0;
    let difference = Difference::between(&before, &after, Rgba([230, 190, 60, 255]), || {
        tiles += 1;
        tiles == 1
    });
    assert!(difference.is_none());
    assert_eq!(tiles, 2);
}

/// Most of the frame belongs to neither image. The last column and row belong to only one each.
#[test]
fn a_wide_bitmap_and_a_tall_svg_compare_only_their_overlap_at_the_same_scale() {
    let Some(Side::Image(before)) = side(Ok(image(&png(16_384))), None, None) else { panic!("image") };
    let Side::Image(after) = drawn(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1025">
        <rect width="1" height="1025" fill="#c81e1e"/>
        <rect y="3" width="1" height="1" fill="white"/></svg>"##,
    ) else {
        panic!("drawing")
    };

    let diff = Difference::between(&before, &after, Rgba([230, 190, 60, 255]), || true).unwrap();

    assert_eq!(diff.changed, 1);
    assert_eq!(diff.places, [Place { x: 0, y: 3, width: 1, height: 1 }]);
    assert_eq!(diff.size, PixelSize::new(16_384, 1025));
    assert_eq!(
        diff.uncovered,
        [Place { x: 1, y: 0, width: 16_383, height: 4 }, Place { x: 0, y: 4, width: 1, height: 1021 },]
    );
}
