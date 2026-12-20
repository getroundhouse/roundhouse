//! The files a workspace changed and the patch of the one being read. Each app draws its own list and reader.

mod comments;
mod listed;
mod listing;
mod one_file;
pub use listed::Diffed;
pub use listing::{ChangedEntry, ChangedRow, Held, Listing};

mod review_view;
pub use review_view::{Review, ReviewEvent};
