use std::time::{Duration, Instant};

use gpui_kit::{App, Bounds, Pixels, Window, point, px, size};
use look::motion::{LIFT, OPENS, lift};

/// Capture the start once, even when the hub answers before the first frame.
#[derive(Clone, Copy)]
pub struct Lift(Instant);

impl Lift {
    pub fn begin(cx: &App) -> Self {
        Self(cx.background_executor().now())
    }

    pub fn frame(self, window: &mut Window, cx: &App) -> Flight {
        let elapsed = cx.background_executor().now().saturating_duration_since(self.0);
        let frame = Flight::at(elapsed, cx.reduce_motion());
        if frame.elapsed < frame.landing() + OPENS {
            window.request_animation_frame();
        }
        frame
    }
}

/// Compare the actual line endings in the two layouts. An overflowing editor or strip reveals everything in place.
#[derive(Clone, Copy, Debug)]
pub enum Part {
    Words { same_breaks: bool },
    Image,
    File { beside_image: bool },
}

#[derive(Clone, Copy)]
pub struct Flight {
    elapsed: Duration,
    reduced: bool,
}

impl Flight {
    const REVEAL: Duration = Duration::from_millis(170);

    pub fn at(elapsed: Duration, reduced: bool) -> Self {
        Self { elapsed, reduced }
    }

    fn landing(self) -> Duration {
        if self.reduced { Self::REVEAL } else { LIFT }
    }

    pub fn moving(self) -> bool {
        self.elapsed < self.landing()
    }

    fn share(self, start_ms: u64, end: Duration) -> f32 {
        let start = Duration::from_millis(start_ms);
        (self.elapsed.saturating_sub(start).as_secs_f32() / end.saturating_sub(start).as_secs_f32()).min(1.0)
    }

    fn travel(self, start_ms: u64, end: Duration) -> f32 {
        if self.reduced { 1.0 } else { lift(self.share(start_ms, end)) }
    }

    fn fade(self, start_ms: u64, end: Duration) -> f32 {
        gpui_kit::base::animation::ease_out_cubic(self.share(start_ms, end))
    }

    pub(super) fn down(self) -> f32 {
        self.travel(0, Duration::from_millis(310))
    }

    pub(super) fn wider(self) -> f32 {
        self.travel(60, LIFT)
    }

    pub(super) fn heading(self) -> f32 {
        1.0 - self.fade(0, Duration::from_millis(if self.reduced { 140 } else { 66 }))
    }

    pub(super) fn chrome(self) -> f32 {
        self.fade(0, Duration::from_millis(155))
    }

    /// A ready chat takes over at landing. Only show creation progress if we're still waiting then.
    pub fn progress(self) -> f32 {
        let waiting = self.elapsed.saturating_sub(self.landing());
        gpui_kit::base::animation::ease_out_cubic((waiting.as_secs_f32() / OPENS.as_secs_f32()).min(1.0))
    }

    pub fn pending(self) -> f32 {
        if self.reduced { 0.6 } else { 1.0 - 0.4 * self.fade(156, Duration::from_millis(316)) }
    }

    pub(super) fn background(self, files: bool) -> f32 {
        if files { self.fade(104, Duration::from_millis(212)) } else { self.fade(32, Duration::from_millis(164)) }
    }

    /// Positions are relative to the pane. Chips that change rows fade in below the images so they never cross.
    pub fn place(self, part: Part, from: Bounds<Pixels>, to: Bounds<Pixels>, clipped: bool) -> (Bounds<Pixels>, f32) {
        let carry = match part {
            Part::Words { same_breaks } => same_breaks && from.origin.y - to.origin.y > px(32.0),
            Part::Image => true,
            Part::File { beside_image } => !beside_image,
        };
        if self.reduced || clipped || !carry {
            let alpha = if self.reduced {
                self.fade(0, Self::REVEAL)
            } else if !clipped && matches!(part, Part::File { beside_image: true }) {
                self.fade(184, Duration::from_millis(289))
            } else {
                self.fade(60, Duration::from_millis(214))
            };
            return (to, alpha);
        }
        let up = self.travel(0, Duration::from_millis(288));
        let across = self.travel(36, Duration::from_millis(284));
        let position = point(
            from.origin.x + (to.origin.x - from.origin.x) * across,
            from.origin.y + (to.origin.y - from.origin.y) * up,
        );
        let extent = if matches!(part, Part::Image) {
            size(
                from.size.width + (to.size.width - from.size.width) * up,
                from.size.height + (to.size.height - from.size.height) * up,
            )
        } else {
            to.size
        };
        (Bounds::new(position, extent), 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions() -> (Bounds<Pixels>, Bounds<Pixels>) {
        let from = Bounds::new(point(px(40.0), px(300.0)), size(px(80.0), px(64.0)));
        let to = Bounds::new(point(px(500.0), px(100.0)), size(px(150.0), px(120.0)));
        (from, to)
    }

    #[test]
    fn the_composer_starts_down_before_it_widens_and_settles_with_the_prompt() {
        let first = Flight::at(LIFT / 8, false);
        assert!(first.down() > 0.0);
        assert!(first.wider().abs() < f32::EPSILON);
        assert!(first.moving());
        let (from, to) = positions();
        for elapsed in [LIFT, LIFT * 2] {
            let end = Flight::at(elapsed, false);
            assert!(!end.moving());
            assert!((end.down() - 1.0).abs() < f32::EPSILON);
            assert!((end.wider() - 1.0).abs() < f32::EPSILON);
            assert!((end.pending() - 0.6).abs() < f32::EPSILON);
            assert_eq!(end.place(Part::Image, from, to, false).0, to);
        }
    }

    #[test]
    fn the_creating_label_waits_for_landing_without_holding_up_the_chat() {
        for reduced in [false, true] {
            let land = Flight::at(Duration::ZERO, reduced).landing();
            let ready = Flight::at(land, reduced);
            assert!(!ready.moving());
            assert!(ready.progress().abs() < f32::EPSILON);
            assert!((Flight::at(land + OPENS, reduced).progress() - 1.0).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn an_image_grows_while_a_file_that_changes_rows_waits_below_it() {
        let (from, to) = positions();
        let frame = Flight::at(LIFT / 3, false);
        let (image, _) = frame.place(Part::Image, from, to, false);
        assert!(to.top() < image.top() && image.top() < from.top());
        assert!(from.size.height < image.size.height && image.size.height < to.size.height);
        let (file, opacity) = frame.place(Part::File { beside_image: true }, from, to, false);
        assert_eq!(file, to);
        assert!(opacity.abs() < f32::EPSILON);
        let carried = frame.place(Part::File { beside_image: false }, from, to, false);
        assert_eq!(carried.0.origin, image.origin);
        assert!((carried.1 - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn only_visible_words_with_matching_line_breaks_travel() {
        let (from, to) = positions();
        let frame = Flight::at(LIFT / 4, false);
        let words = Part::Words { same_breaks: true };
        assert_ne!(frame.place(words, from, to, false).0.origin, to.origin);
        for (part, clipped) in [(words, true), (Part::Words { same_breaks: false }, false), (Part::Image, true)] {
            let (position, opacity) = frame.place(part, from, to, clipped);
            assert_eq!(position, to);
            assert!(opacity > 0.0 && opacity < 1.0);
        }
    }

    #[test]
    fn reduced_motion_puts_everything_in_place_before_the_fade() {
        let (from, to) = positions();
        let first = Flight::at(Duration::ZERO, true);
        assert!((first.down() - 1.0).abs() < f32::EPSILON);
        assert!((first.wider() - 1.0).abs() < f32::EPSILON);
        let (position, opacity) = first.place(Part::Image, from, to, false);
        assert_eq!(position, to);
        assert!(opacity.abs() < f32::EPSILON);
        let end = Flight::at(Flight::REVEAL, true);
        assert!(!end.moving());
        assert!((end.place(Part::Image, from, to, false).1 - 1.0).abs() < f32::EPSILON);
    }
}
