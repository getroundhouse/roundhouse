pub use editing::{FileViewEvent, Leaving};
pub(crate) use preview::{FilePreview, is_drawing, is_markdown};
pub(crate) use reading::{Read, Unshown, hash, what_it_gives};
pub(crate) use video::SystemOpens;
#[cfg(any(test, feature = "testing"))]
pub use video::opened_with_system;

mod blocked;
mod contents;
mod editing;
mod following;
mod header;
mod linked_line;
mod outside;
mod preview;
mod reading;
mod video;

mod viewer;
use contents::Contents;
pub use viewer::FileView;
pub(crate) use viewer::KEY_CONTEXT;
