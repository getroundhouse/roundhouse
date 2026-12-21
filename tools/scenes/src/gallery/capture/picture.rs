use std::sync::Arc;
use std::time::{Duration, Instant};

use client_core::RecordsFeed;
use gpui_kit::PlatformTextSystem;
use image::RgbaImage;

use super::{Driver, Picture, TIMEOUT, open, selected_pane};
use crate::gallery::frame;
use crate::gallery::steps::Screen;
use crate::{Capture, SceneWindow};

const SAME_IN_A_ROW: usize = 3;
/// How long to give work on real threads a chance to change the screen between pictures.
const BETWEEN_PICTURES: Duration = Duration::from_millis(50);

#[cfg(test)]
pub(crate) fn take(screen: &Screen, text_system: &Arc<dyn PlatformTextSystem>) -> (Picture, Vec<String>) {
    let capture = take_with_its_window(screen, text_system);
    (capture.picture, capture.problems)
}

/// The scene in its frame and the whole window it was cropped from.
#[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
pub(crate) fn take_with_its_window(screen: &Screen, text_system: &Arc<dyn PlatformTextSystem>) -> Capture {
    let (_dir, mut app) = open(screen.hub, screen.steps, screen.frame.in_the_column(), text_system);
    for step in screen.steps {
        app.step(step);
    }
    let capture = app.settle();
    let (crop, mut problems) = app
        .cx
        .update_window(app.handle, |_, window, cx| frame::crop(screen, window, &capture.image, cx))
        .expect("crop the gallery frame");
    app.close();
    let settled = capture.problem.is_none();
    problems.extend(capture.problem);
    let (image, window) = match crop {
        Some(image) => (image, SceneWindow::CroppedFrom(capture.image)),
        None => (capture.image, SceneWindow::SameAsPicture),
    };
    Capture { picture: Picture { image, settled }, window, problems }
}

pub(super) struct Screenshot {
    pub(super) image: RgbaImage,
    pub(super) problem: Option<String>,
}

impl Driver {
    pub(super) fn settle(&mut self) -> Screenshot {
        // Opening a child tab starts its own reader after the main chat is ready.
        self.wait("the open subagent tab to load", |view, cx| {
            selected_pane(view)
                .and_then(|pane| pane.read(cx).subagent_transcript())
                .is_none_or(|t| t.read(cx).window_ready())
        });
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

    /// Taken once the hub has said what the window asks it, since that arrives on real threads, later than a few
    /// pictures alike can tell.
    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    fn picture(&mut self) -> Screenshot {
        self.references_said();
        let image = self.cx.capture_screenshot(self.handle).expect("take a picture of the gallery frame");
        Screenshot { image, problem: None }
    }

    /// Draws frames until the hub has said what each reference the window shows is, since one is drawn as the link
    /// it's written as until then. A hub that can't be reached says nothing more, so there's nothing to wait for.
    pub(super) fn references_said(&mut self) {
        waiting::thread::until_ok(TIMEOUT, || {
            self.frame();
            let unsaid = self.unsaid_references();
            if unsaid.is_empty() {
                Ok(())
            } else {
                Err(format!("timed out waiting for the hub to say what {} is", unsaid.join(", ")))
            }
        });
    }

    /// Read from what the app has taken in of the records, since what it hasn't, it hasn't drawn.
    fn unsaid_references(&mut self) -> Vec<String> {
        let view = self.view.clone();
        self.cx.update(|cx| {
            let view = view.read(cx);
            let Some(feed) = view.feed().filter(RecordsFeed::connected) else { return Vec::new() };
            feed.chips().unsaid(view.records())
        })
    }
}
