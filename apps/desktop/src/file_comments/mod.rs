//! One draft, one set of saved comments and the same controls in both views of the file tab.

mod annotations;
mod cards;
mod comments;
mod control;
mod dictating;
mod draft;
mod gesture;
mod saving;
mod source;

pub(crate) use comments::LayoutChanged;
pub use comments::{Comments, CommentsEvent};
pub use draft::{Draft, LineAt};
pub(crate) use source::current_line;
