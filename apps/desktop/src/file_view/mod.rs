pub(crate) use lines::{Line, Lines, TAB};
pub(crate) use preview::{FilePreview, is_drawing, is_markdown};
pub(crate) use reading::{HIGHLIGHT_UP_TO, Read, Unshown, hash, what_it_gives};
pub(crate) use video::SystemOpens;
#[cfg(any(test, feature = "testing"))]
pub use video::opened_with_system;

mod lines;
mod preview;
mod reading;
mod video;

mod viewer;
use viewer::Contents;
pub use viewer::FileView;
pub(crate) use viewer::{line_height, numbers_width};
