//! The system draws the pointer rather than the window, so a window's picture doesn't have it. The clip's frames are
//! kept without it.

#![cfg(test)]

use image::{Rgba, RgbaImage};

use crate::gallery::capture::Pointer;
use crate::gallery::frame::to_pixels;
use crate::gallery::steps::Frames;

/// To its outside, in points.
const RADIUS: f32 = 9.0;
/// In points.
const RING: f32 = 2.0;
/// On each side of it, in points.
const EDGE: f32 = 0.75;
/// Fading as it goes.
const CLICK_SHOWS: Frames = Frames(15);
/// How much white fills the ring as a click starts.
const FILL: f32 = 0.6;
const DARK: f32 = 0.5;

pub(crate) fn draw(frame: &mut RgbaImage, pointer: Pointer) {
    let scale = pointer.scale;
    let (centre_x, centre_y) = (pointer.x * scale, pointer.y * scale);
    let (outer, ring, edge) = (RADIUS * scale, RING * scale, EDGE * scale);
    let inner = outer - ring;
    let clicked = pointer.since_click.filter(|since| *since < CLICK_SHOWS);
    let fill = clicked.map_or(0.0, |since| FILL * (1.0 - through(since, CLICK_SHOWS)));
    let reach = outer + edge + 1.0;
    let (left, top) = (to_pixels(pointer.x - reach / scale, scale), to_pixels(pointer.y - reach / scale, scale));
    let (right, bottom) = (to_pixels(pointer.x + reach / scale, scale), to_pixels(pointer.y + reach / scale, scale));
    for y in top..bottom.min(frame.height()) {
        for x in left..right.min(frame.width()) {
            let distance = (pixel_centre(x) - centre_x).hypot(pixel_centre(y) - centre_y);
            let dark = DARK * (cover(distance, outer, outer + edge) + cover(distance, inner - edge, inner));
            let white = cover(distance, inner, outer) + fill * cover(distance, 0.0, inner - edge);
            let pixel = frame.get_pixel_mut(x, y);
            *pixel = over(over(*pixel, [0.0, 0.0, 0.0], dark.min(1.0)), [255.0, 255.0, 255.0], white.min(1.0));
        }
    }
}

/// Softened over a pixel so the ring's edges aren't jagged.
fn cover(distance: f32, from: f32, to: f32) -> f32 {
    (distance - from + 0.5).clamp(0.0, 1.0) * (to - distance + 0.5).clamp(0.0, 1.0)
}

fn through(Frames(part): Frames, Frames(whole): Frames) -> f32 {
    let float = |frames: u32| f32::from(u16::try_from(frames).unwrap());
    float(part) / float(whole)
}

fn over(pixel: Rgba<u8>, colour: [f32; 3], amount: f32) -> Rgba<u8> {
    let [r, g, b, a] = pixel.0;
    let mix = |under: u8, over: f32| byte(f32::from(under) * (1.0 - amount) + over * amount);
    Rgba([mix(r, colour[0]), mix(g, colour[1]), mix(b, colour[2]), a])
}

#[expect(clippy::cast_precision_loss, reason = "a pixel's place in a frame, which f32 holds exactly")]
fn pixel_centre(at: u32) -> f32 {
    at as f32 + 0.5
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to a byte's range first")]
fn byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}
