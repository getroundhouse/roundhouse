use std::time::{Duration, Instant};

use image::RgbaImage;

use crate::Picture;

const SAME_IN_A_ROW: usize = 3;
/// How long to give work on real threads a chance to change the screen between pictures.
const BETWEEN_PICTURES: Duration = Duration::from_millis(50);

/// Keep the last frame even on timeout so the gallery can show what kept changing.
pub struct Screenshot {
    pub image: RgbaImage,
    pub problem: Option<String>,
}

impl From<Screenshot> for Picture {
    fn from(shot: Screenshot) -> Self {
        Self { image: shot.image, settled: shot.problem.is_none() }
    }
}

/// The app advances its own frames and waits for its data before each picture.
pub fn settle(timeout: Duration, mut draw: impl FnMut() -> RgbaImage) -> Screenshot {
    let deadline = Instant::now() + timeout;
    let mut last = draw();
    let (mut taken, mut same, mut longest) = (1, 1, 1);
    while same < SAME_IN_A_ROW && Instant::now() < deadline {
        #[expect(clippy::disallowed_methods, reason = "the sampling interval between frames drawn on the real clock")]
        std::thread::sleep(BETWEEN_PICTURES);
        let next = draw();
        same = if next == last { same + 1 } else { 1 };
        longest = longest.max(same);
        taken += 1;
        last = next;
    }
    let problem = (same < SAME_IN_A_ROW).then(|| {
        format!(
            "timed out after {timeout:?} waiting for {SAME_IN_A_ROW} matching pictures at least \
             {BETWEEN_PICTURES:?} apart. Took {taken} pictures and at most {longest} matched in a row"
        )
    });
    Screenshot { image: last, problem }
}
