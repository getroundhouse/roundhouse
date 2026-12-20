//! A test's window doesn't draw again for something that only asked for the next frame, and its clock stands still,
//! so the driver opens the app with Reduce Motion on, and a test of something that moves plays it from here.
#![cfg(test)]

use std::time::Duration;

use gpui_kit::AppContext as _;
use gpui_kit::test::TestWindowExt as _;

use super::Ui;

const SETTLES_WITHIN: usize = 500;

/// On a display that draws 60 a second.
pub(super) const A_FRAME: Duration = Duration::from_nanos(16_666_667);

impl Ui<'_> {
    /// A test has no display, so what waits for the next frame otherwise waits until something else is drawn. Returns
    /// how many things were waiting for it.
    pub(crate) fn bring_the_next_frame(&mut self) -> usize {
        self.cx.update_window(self.handle, |_, window, cx| window.simulate_next_frame(cx)).unwrap()
    }

    /// Presses each key a frame after the last, as someone does while the app moves something a step a frame, so a key
    /// never lands partway through. They're let go once the last is drawn, since GPUI draws a window that changed
    /// before it takes a key.
    pub(crate) fn press_a_frame_apart(&mut self, keys: &[&str]) {
        let mut held = Vec::new();
        for key in keys {
            self.cx.executor().advance_clock(A_FRAME);
            self.frame();
            let down = self.cx.update_window(self.handle, |_, window, cx| {
                let down = window.between_frames().key_down(key, cx);
                window.simulate_next_frame(cx);
                down
            });
            held.push(down.unwrap());
        }
        self.frame();
        let let_go = |_, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            for key in held {
                window.between_frames().key_up(key, cx);
            }
        };
        self.cx.update_window(self.handle, let_go).unwrap();
    }

    pub(crate) fn allow_motion(&mut self) {
        self.cx.update(|cx| cx.set_reduce_motion(false));
    }

    /// Returns how many things had asked, which is none once everything has come to rest.
    pub(crate) fn play(&mut self, time: Duration) -> usize {
        self.frame();
        self.cx.executor().advance_clock(time);
        let asked = self.bring_the_next_frame();
        self.frame();
        asked
    }

    /// Panics if something never stops asking. It returns straight after finding nothing waiting, since a page of
    /// history taken up after the last look would leave work it hadn't asked a frame for yet.
    pub(crate) fn settle(&mut self, step: Duration) {
        for _ in 0..SETTLES_WITHIN {
            // Whatever has arrived is taken up and drawn last, so nothing runs between that and the look at what's
            // waiting.
            self.cx.executor().advance_clock(step);
            self.frame();
            if self.bring_the_next_frame() == 0 {
                return;
            }
        }
        panic!("something is still asking for frames after {SETTLES_WITHIN} of them");
    }
}
