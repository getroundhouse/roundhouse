use super::parts::Board;
use crate::model;
use crate::refusal::Refusal;

/// A board's function, whose board passed the check, so it can be drawn.
#[derive(Clone, Copy, Debug)]
pub struct Checked(fn() -> Board);

impl Checked {
    /// Every refusal of the board `made` makes, both of how it's written and of the board it says.
    pub fn new(made: fn() -> Board) -> Result<Self, Vec<Refusal>> {
        made().built()?;
        Ok(Checked(made))
    }

    /// The board, made again, as it is for each frame it's drawn in, since a component's builder is used up as it's
    /// drawn.
    pub(crate) fn board(self) -> model::Board {
        // A board's function takes nothing and keeps nothing, so it makes the board that passed the check.
        (self.0)().built().unwrap_or_else(|_| model::Board::untitled())
    }
}
