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

    let same = Difference::between(&before, &before, colour).unwrap();
    let moved = Difference::between(&before, &after, colour).unwrap();

    assert_eq!((same.changed, same.size), (0, PixelSize::new(40, 30)));
    assert_eq!(moved.places, [Place { x: 10, y: 10, width: 14, height: 4 }]);
}
