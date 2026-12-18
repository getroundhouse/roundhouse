use super::parts::Board;
use crate::model::{self, Status};
use crate::refusal::Refusal;

/// A board's function, whose board passed the check, so it can be drawn, with the app scenes it shows.
#[derive(Clone, Debug)]
pub struct Checked {
    made: fn() -> Board,
    /// Whether it's drawn without full windows, as [`Checked::without_windows`] says.
    omit_windows: bool,
}

impl Checked {
    /// Check the board, including the names of scenes, without drawing it.
    pub fn new(made: fn() -> Board) -> Result<Self, Vec<Refusal>> {
        made().checked()?;
        Ok(Checked { made, omit_windows: false })
    }

    /// Keep the component comparison independent of the rest of the window.
    #[must_use]
    pub fn without_windows(mut self) -> Self {
        self.omit_windows = true;
        self
    }

    /// Where it stands, as its file says.
    pub fn status(&self) -> Status {
        self.board().status
    }

    /// The board, made again, as it is for each frame it's drawn in, since a component's builder is used up as it's
    /// drawn. A board's function takes nothing and keeps nothing, so it makes the board that passed the check.
    pub(crate) fn board(&self) -> model::Board {
        let made = (self.made)().passed();
        if self.omit_windows { made.without_windows() } else { made }
    }
}
