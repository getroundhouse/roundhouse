//! The app lays the diff out itself, rather than with the kit's `Diff`, which shows only the lines in git's patch, and
//! shows its lines in the viewer the file tab's lines are in, which keeps where it's scrolled to and what's selected as
//! the diff is loaded again. `docs/standards/gpui.md` has why.

pub use draft::{Draft, LineAt};
pub use view::DiffView;

mod annotations;
mod draft;
mod draw;
use client_ui::diff::{feed, layout};
mod feeding;
#[cfg(feature = "testing")]
pub mod on_boards;
mod rendered;
mod view;
mod viewer;

mod diff_view;
pub use diff_view::{FileDiff, FileDiffEvent};

mod dictating;
