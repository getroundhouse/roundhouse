use super::handheld::Handheld;
use super::parts::Board;
use crate::model;
use crate::refusal::Refusal;
use crate::screens::Screens;

/// A board's function, whose board passed the check, so it can be drawn, and the screens it shows.
#[derive(Clone, Debug)]
pub struct Checked {
    made: fn() -> Board,
    screens: Screens,
    handheld: Option<Handheld>,
    reach: look::Reach,
}

impl Checked {
    /// Every refusal of the board `made` makes, both of how it's written and of the board it says. A screen it shows
    /// is one of `screens`, by its name.
    pub fn new(made: fn() -> Board, screens: &Screens) -> Result<Self, Vec<Refusal>> {
        made().built(screens)?;
        Ok(Checked { made, screens: screens.clone(), handheld: None, reach: look::Reach::Desk })
    }

    /// The board, made again, as it is for each frame it's drawn in, since a component's builder is used up as it's
    /// drawn. A board's function takes nothing and keeps nothing, so it makes the board that passed the check.
    pub(crate) fn board(&self) -> model::Board {
        (self.made)().passed()
    }

    /// What draws each part that's `.handheld()`. Without one, a board that has such a part isn't drawn.
    #[must_use]
    pub fn handheld_drawn_by(mut self, drawer: Handheld) -> Self {
        self.handheld = Some(drawer);
        self
    }

    pub(crate) fn handheld(&self) -> Option<&Handheld> {
        self.handheld.as_ref()
    }

    /// Drawn at a handheld's sizes, all of it, where it's otherwise drawn at a desk's. The run that draws a part that's
    /// `.handheld()` for another draws its board this way.
    #[must_use]
    pub fn at_a_handheld(mut self) -> Self {
        self.reach = look::Reach::Handheld;
        self
    }

    pub(crate) fn reach(&self) -> look::Reach {
        self.reach
    }

    pub(crate) fn screens(&self) -> &Screens {
        &self.screens
    }
}
