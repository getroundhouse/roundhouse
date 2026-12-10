#![cfg(test)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::PlatformTextSystem;
use image::RgbaImage;

use super::{Driver, Picture, TIMEOUT, open};
use crate::gallery::frame;
use crate::gallery::steps::{Screen, Step};

const SAME_IN_A_ROW: usize = 3;
/// How long to give work on real threads a chance to change the screen between pictures.
const BETWEEN_PICTURES: Duration = Duration::from_millis(50);

pub(crate) fn take(screen: &Screen, text_system: &Arc<dyn PlatformTextSystem>) -> (Picture, Vec<String>) {
    let (picture, _, problems) = take_with_its_window(screen, text_system);
    (picture, problems)
}

/// As [`take`], with the whole window the screen's picture was cropped from.
pub(crate) fn take_with_its_window(
    screen: &Screen,
    text_system: &Arc<dyn PlatformTextSystem>,
) -> (Picture, RgbaImage, Vec<String>) {
    let saved_hubs = screen
        .steps
        .iter()
        .find_map(|step| match step {
            Step::SavedHubs(names) => Some(*names),
            _ => None,
        })
        .unwrap_or(&[]);
    let (_dir, mut app) = open(screen.world, saved_hubs, screen.frame.in_the_column(), text_system);
    for step in screen.steps {
        app.step(step);
    }
    let capture = app.settle();
    let capture = app.without_the_chats_scrollbar(screen, capture);
    let (image, mut problems) = app
        .cx
        .update_window(app.handle, |_, window, cx| frame::crop(screen, window, &capture.image, cx))
        .expect("crop the gallery frame");
    app.close();
    let settled = capture.problem.is_none();
    problems.extend(capture.problem);
    (Picture { image, settled }, capture.image, problems)
}

pub(super) struct Capture {
    pub(super) image: RgbaImage,
    pub(super) draw_started: Instant,
    pub(super) problem: Option<String>,
}

impl Driver {
    pub(super) fn settle(&mut self) -> Capture {
        let deadline = Instant::now() + TIMEOUT;
        let mut last = self.picture();
        let (mut taken, mut same, mut longest) = (1, 1, 1);
        while same < SAME_IN_A_ROW && Instant::now() < deadline {
            // What mustn't happen is the screen changing between pictures.
            waiting::thread::for_what_mustnt_happen(BETWEEN_PICTURES);
            let next = self.picture();
            same = if next.image == last.image { same + 1 } else { 1 };
            longest = longest.max(same);
            taken += 1;
            last = next;
        }
        if same < SAME_IN_A_ROW {
            last.problem = Some(format!(
                "timed out after {TIMEOUT:?} waiting for {SAME_IN_A_ROW} matching pictures at least \
                 {BETWEEN_PICTURES:?} apart. Took {taken} pictures and at most {longest} matched in a row"
            ));
        }
        last
    }

    fn picture(&mut self) -> Capture {
        let draw_started = self.frame();
        let image = self.cx.capture_screenshot(self.handle).expect("take a picture of the gallery frame");
        Capture { image, draw_started, problem: None }
    }
}
