use crate::id::Id;

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("a board is drawn only on a Mac, where its text is set as the app sets it")]
    NotAMac,
    #[error(transparent)]
    Drawing(#[from] headless::Error),
    #[error("nothing on the board has the ID {0}")]
    NoSuchElement(Id),
    #[error("the board was laid out and wasn't found in its window")]
    NotLaidOut,
    #[error(
        "the board is {width:.0} by {height:.0} points, and a board is drawn at most 16,384 points on a side. Set its \
         parts in more columns or rows, so it's less wide or tall, or draw part of it with `--only`"
    )]
    TooBig { width: f32, height: f32 },
    #[error("the board changed between two frames, such as by moving, so its picture wouldn't be the same each time")]
    Unsettled,
}
