use spec_screens::{BOARDS, Picture};

use crate::model::Status;
use crate::outline::Checked;
use crate::render::{RenderError, frames};

/// The pictures expected from one board or the whole gallery, including any that failed comparison.
#[derive(Default)]
pub struct Gallery {
    named: Vec<String>,
    problems: Vec<String>,
}

impl Gallery {
    /// A board that isn't ready has no approved pictures. A ready board with no frames still has its scenes
    /// and their crops checked by layout.
    pub fn check(&mut self, name: &str, board: Checked) -> Result<Option<usize>, RenderError> {
        if board.status() != Status::Ready {
            return Ok(None);
        }
        let drawn = frames(&board.without_windows())?;
        let count = drawn.len();
        for framed in drawn {
            let picture = format!("{name}/{}/{}", framed.drawn_at.called(), framed.id);
            self.problems.extend(BOARDS.look_at(&picture, &Picture { image: framed.image, settled: true }));
            self.named.push(picture);
        }
        Ok(Some(count))
    }

    /// Check the whole tree for unused pictures so that even a board that's gone leaves no pictures behind.
    pub fn problems(self) -> Vec<String> {
        self.problems_in("")
    }

    pub(crate) fn problems_in(mut self, folder: &str) -> Vec<String> {
        let unheld = BOARDS.without_a_name(folder, &self.named);
        self.problems.extend(unheld.into_iter().map(|name| format!("{name}.png is no ready board's frame")));
        self.problems
    }
}
