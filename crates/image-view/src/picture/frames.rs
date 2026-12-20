//! A picture with several frames, such as a GIF, plays wherever it's drawn whole, in step with every other.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::{App, RenderImage, Window};
use image::RgbaImage;

/// When the first picture that plays was drawn, by GPUI's clock, which every one counts its frames from.
static STARTED: OnceLock<Instant> = OnceLock::new();

/// A copy of the first frame in GPUI's channel order.
pub(super) fn first_frame(picture: &RenderImage) -> Option<RgbaImage> {
    let drawn = picture.size(0);
    let (width, height) = (u32::try_from(drawn.width.0).ok()?, u32::try_from(drawn.height.0).ok()?);
    RgbaImage::from_raw(width, height, picture.as_bytes(0)?.to_vec())
}

/// The frame of `picture` to draw now. A still has the one, and so has every picture under Reduce Motion. It asks for
/// the next frame only while the window is in front, so a window behind draws nothing.
pub(super) fn frame_now(picture: &RenderImage, window: &mut Window, cx: &App) -> usize {
    let frames = picture.frame_count();
    if frames < 2 || cx.reduce_motion() {
        return 0;
    }
    if window.is_window_active() {
        window.request_animation_frame();
    }
    let now = cx.background_executor().now();
    let delays: Vec<Duration> = (0..frames).map(|frame| picture.delay(frame).into()).collect();
    frame_at(&delays, now.saturating_duration_since(*STARTED.get_or_init(|| now)))
}

/// The frame showing `elapsed` after the first started, with each shown for its delay, over and over.
fn frame_at(delays: &[Duration], elapsed: Duration) -> usize {
    let whole: Duration = delays.iter().sum();
    if whole.is_zero() {
        return 0;
    }
    let mut left = Duration::from_nanos(u64::try_from(elapsed.as_nanos() % whole.as_nanos()).unwrap_or_default());
    delays
        .iter()
        .position(|delay| {
            let shows = left < *delay;
            left = left.saturating_sub(*delay);
            shows
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::frame_at;

    #[test]
    fn a_picture_shows_each_frame_for_its_delay_and_starts_over() {
        let delays = [100, 50, 200].map(Duration::from_millis);
        let at = |ms: u64| frame_at(&delays, Duration::from_millis(ms));

        assert_eq!([at(0), at(99), at(100), at(149), at(150), at(349)], [0, 0, 1, 1, 2, 2]);
        assert_eq!([at(350), at(460), at(700 + 120)], [0, 1, 1], "over again");
        assert_eq!(frame_at(&[Duration::ZERO; 3], Duration::from_secs(1)), 0, "one that says no delays holds still");
    }
}
