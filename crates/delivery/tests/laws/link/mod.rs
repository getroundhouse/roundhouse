//! Two ends of a link and the connections between them, as a test drives them: one tells, asks, calls and says, and
//! the other handles, answers and replies. Neither keeps anything but in memory, except what the second records of
//! what it handled.

mod checks;
mod model;

pub(crate) use model::{Link, Step};
