use crate::id::Id;
use crate::refusal::{Refusal, listed};

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("a board is drawn only on a Mac, where its text is set as the app sets it")]
    NotAMac,
    #[error(transparent)]
    Drawing(#[from] headless::Error),
    #[error("nothing on the board has the ID {id}{}", meant(.nearest))]
    NoSuchElement { id: Id, nearest: Vec<String> },
    #[error("{id} is inside {component}, which draws it, so it has no box. Name the component instead")]
    InAComponent { id: Id, component: String },
    #[error("the board was laid out and wasn't found in its window")]
    NotLaidOut,
    #[error(
        "the board is {width:.0} by {height:.0} points, and a board is drawn at most 16,384 points on a side. Set its \
         parts in more columns or rows, so it's less wide or tall, or look at part of it with `look`"
    )]
    TooBig { width: f32, height: f32 },
    /// A cut or ring can be checked only once its scene has been drawn.
    #[error("the board is refused")]
    Refused(Vec<Refusal>),
    #[error("couldn't draw scene `{name}`: {why}")]
    Scene { name: String, why: String },
    #[error("the board changed between two frames, such as by moving, so its picture wouldn't be the same each time")]
    Unsettled,
}

/// The IDs it could be, as a question.
fn meant(nearest: &[String]) -> String {
    if nearest.is_empty() { String::new() } else { format!(". Did you mean {}?", listed(nearest)) }
}
