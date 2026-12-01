//! The app draws the diff itself, rather than with the kit's `Diff`, which shows only the lines in git's patch, and
//! keeps what's open, where it's scrolled to and what's selected with what it draws, so a diff loaded again lost them.
//! `docs/standards/gpui.md` has why.

pub use draft::{Draft, LineAt};
pub(crate) use selection::KEY_CONTEXT;
pub use view::DiffView;

mod annotations;
mod draft;
mod draw;
mod layout;
mod list;
mod opened;
mod rendered;
mod selection;
mod shown;
mod sides;
mod view;

mod diff_view;
pub use diff_view::{FileDiff, FileDiffEvent};

mod dictating;
