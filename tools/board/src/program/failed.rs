use std::path::PathBuf;

use crate::refusal::{Refusal, listed};
use crate::render::RenderError;

/// Why the program did nothing with a board.
#[derive(Debug, thiserror::Error)]
pub(super) enum Failed {
    #[error("there's no board `{name}` in design/boards{}", suggested(.nearest, .boards))]
    NoSuchBoard { name: String, nearest: Vec<String>, boards: Vec<&'static str> },
    /// The board is refused, for each of these.
    #[error("the board is refused")]
    Refused { file: PathBuf, refusals: Vec<Refusal> },
    #[cfg(target_os = "macos")]
    #[error("{}\n\nSee the drawn pictures in .context/gallery/boards/.", .0.join("\n"))]
    Gallery(Vec<String>),
    #[error(transparent)]
    Render(RenderError),
    #[error("couldn't write {}", .out.display())]
    Write {
        out: PathBuf,
        #[source]
        source: image::ImageError,
    },
}

/// The names it could be, or every board where none is near.
fn suggested(nearest: &[String], boards: &[&str]) -> String {
    if nearest.is_empty() {
        format!(". It has {}", listed(boards))
    } else {
        format!(". Did you mean {}?", listed(nearest))
    }
}
