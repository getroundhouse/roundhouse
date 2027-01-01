//! Made-up images for the screens, drawn from rectangles so they come out the same on every run.

use std::io::Cursor;

use image::{Rgba, RgbaImage};

const PANE: Rgba<u8> = Rgba([0x15, 0x13, 0x12, 0xff]);
const SIDEBAR: Rgba<u8> = Rgba([0x1a, 0x17, 0x15, 0xff]);
const EDGE: Rgba<u8> = Rgba([0x2a, 0x26, 0x24, 0xff]);
const TEXT: Rgba<u8> = Rgba([0x8a, 0x84, 0x7f, 0xff]);
const FAINT: Rgba<u8> = Rgba([0x4a, 0x45, 0x41, 0xff]);
const GREEN: Rgba<u8> = Rgba([0x3f, 0xb9, 0x50, 0xff]);

/// Unless `overlapping`, the badge sits after the workspace's name, where it should. Its rows end above 240.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(crate) fn badge(height: u32, overlapping: bool) -> Vec<u8> {
    let mut image = RgbaImage::from_pixel(720, height, PANE);
    fill(&mut image, (0, 0), (250, height), SIDEBAR);
    fill(&mut image, (250, 0), (1, height), EDGE);
    for (row, name) in [120, 96, 150, 104, 130].into_iter().enumerate() {
        let y = 60 + 40 * u32::try_from(row).unwrap();
        fill(&mut image, (22, y), (12, 12), FAINT);
        fill(&mut image, (44, y + 2), (name, 8), TEXT);
    }
    let x = if overlapping { 118 } else { 148 };
    fill(&mut image, (x, 96), (58, 20), GREEN);
    fill(&mut image, (x + 10, 103), (38, 6), PANE);
    for (line, width) in [380, 410, 300, 360].into_iter().enumerate() {
        fill(&mut image, (290, 60 + 28 * u32::try_from(line).unwrap()), (width, 8), FAINT);
    }
    encode(&image)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(crate) fn terminal() -> Vec<u8> {
    let mut image = RgbaImage::from_pixel(640, 360, Rgba([0x0e, 0x0d, 0x0c, 0xff]));
    for (line, (width, color)) in
        [(300, TEXT), (420, TEXT), (260, TEXT), (480, Rgba([0xd0, 0x4a, 0x4a, 0xff]))].into_iter().enumerate()
    {
        fill(&mut image, (24, 30 + 26 * u32::try_from(line).unwrap()), (width, 9), color);
    }
    encode(&image)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(crate) fn signal_board() -> Vec<u8> {
    const RED: Rgba<u8> = Rgba([0xd0, 0x4a, 0x4a, 0xff]);
    const AMBER: Rgba<u8> = Rgba([0xd8, 0x9a, 0x3a, 0xff]);
    let mut image = RgbaImage::from_pixel(600, 340, PANE);
    fill(&mut image, (0, 0), (600, 36), SIDEBAR);
    fill(&mut image, (0, 36), (600, 1), EDGE);
    for (x, width) in [(16, 10), (34, 10), (52, 10), (90, 260)] {
        fill(&mut image, (x, 13), (width, 10), FAINT);
    }
    for (row, (color, name)) in
        [(GREEN, 140), (AMBER, 110), (GREEN, 160), (RED, 120), (RED, 130), (GREEN, 100)].into_iter().enumerate()
    {
        let y = 66 + 42 * u32::try_from(row).unwrap();
        fill(&mut image, (32, y), (16, 16), color);
        fill(&mut image, (64, y + 4), (name, 8), TEXT);
        fill(&mut image, (440, y + 4), (120, 8), FAINT);
    }
    encode(&image)
}

pub(crate) fn setting(on: bool) -> Vec<u8> {
    let mut image = RgbaImage::from_pixel(460, 76, PANE);
    fill(&mut image, (20, 22), (150, 9), TEXT);
    fill(&mut image, (20, 44), (240, 7), FAINT);
    let (track, knob) = if on { (GREEN, 404) } else { (EDGE, 386) };
    fill(&mut image, (384, 26), (42, 24), track);
    fill(&mut image, (knob, 29), (18, 18), TEXT);
    encode(&image)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(crate) fn signal_at_caution() -> Vec<u8> {
    const GROUND: Rgba<u8> = Rgba([0x23, 0x2b, 0x33, 0xff]);
    const HEAD: Rgba<u8> = Rgba([0x0e, 0x0d, 0x0c, 0xff]);
    const AMBER: Rgba<u8> = Rgba([0xf0, 0xa8, 0x30, 0xff]);
    let mut image = RgbaImage::from_pixel(240, 240, GROUND);
    fill(&mut image, (112, 150), (16, 70), FAINT);
    fill(&mut image, (84, 210), (72, 10), FAINT);
    fill(&mut image, (90, 30), (60, 124), HEAD);
    for (lamp, color) in [EDGE, AMBER, EDGE].into_iter().enumerate() {
        fill(&mut image, (104, 42 + 38 * u32::try_from(lamp).unwrap()), (32, 28), color);
    }
    encode(&image)
}

/// A shop's page, with its search box at the top and a row of products, one of them added to the cart.
pub(crate) fn shop_page() -> Vec<u8> {
    const PAGE: Rgba<u8> = Rgba([0xf4, 0xf1, 0xec, 0xff]);
    const BAR: Rgba<u8> = Rgba([0x23, 0x2b, 0x33, 0xff]);
    const TILE: Rgba<u8> = Rgba([0xff, 0xff, 0xff, 0xff]);
    const INK: Rgba<u8> = Rgba([0x6a, 0x64, 0x5f, 0xff]);
    const AMBER: Rgba<u8> = Rgba([0xf0, 0xa8, 0x30, 0xff]);
    let mut image = RgbaImage::from_pixel(640, 300, PAGE);
    fill(&mut image, (0, 0), (640, 48), BAR);
    fill(&mut image, (20, 18), (70, 12), AMBER);
    fill(&mut image, (120, 12), (380, 24), TILE);
    fill(&mut image, (580, 14), (40, 20), GREEN);
    for tile in 0..3 {
        let x = 20 + 210 * tile;
        fill(&mut image, (x, 72), (190, 210), TILE);
        fill(&mut image, (x + 20, 88), (150, 100), EDGE);
        fill(&mut image, (x + 20, 204), (120, 8), INK);
        fill(&mut image, (x + 20, 220), (60, 8), INK);
        fill(&mut image, (x + 20, 246), (150, 22), if tile == 0 { GREEN } else { AMBER });
    }
    encode(&image)
}

fn fill(image: &mut RgbaImage, (x, y): (u32, u32), (width, height): (u32, u32), color: Rgba<u8>) {
    for py in y..(y + height).min(image.height()) {
        for px in x..(x + width).min(image.width()) {
            image.put_pixel(px, py, color);
        }
    }
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn encode(image: &RgbaImage) -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}
