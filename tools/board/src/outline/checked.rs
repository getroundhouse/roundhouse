use super::parts::Board;
use crate::model::{self, Status};
use crate::refusal::Refusal;
use crate::screens::Screens;

/// A board's function, whose board passed the check, so it can be drawn, and the screens it shows.
#[derive(Clone, Debug)]
pub struct Checked {
    made: fn() -> Board,
    screens: Screens,
    /// Whether it's drawn with only the approved screens, as [`Checked::with_approved_screens_only`] says.
    approved_only: bool,
}

impl Checked {
    /// Every refusal of the board `made` makes, both of how it's written and of the board it says. A screen it shows
    /// is one of `screens`, by its name.
    pub fn new(made: fn() -> Board, screens: &Screens) -> Result<Self, Vec<Refusal>> {
        made().built(screens)?;
        Ok(Checked { made, screens: screens.clone(), approved_only: false })
    }

    /// The board drawn with each screen the gallery draws only when it's asked, a window or a screen from a build, as
    /// an empty box. A checkout may not have drawn those, or drew them from another time, so the rest is drawn the same
    /// in every checkout, as a test of its pictures needs.
    #[must_use]
    pub fn with_approved_screens_only(mut self) -> Self {
        self.approved_only = true;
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
        if self.approved_only { made.with_approved_screens_only() } else { made }
    }

    pub(crate) fn screens(&self) -> &Screens {
        &self.screens
    }
}
