//! It draws nothing: the sidebar of changes lists its files, and the file tab shows one of them.

mod comments;
mod listed;
mod listing;
mod one_file;
pub use listed::Diffed;
pub use listing::{ChangedEntry, ChangedRow, Held, Listing};

mod review_view;
pub use review_view::{Review, ReviewEvent};
