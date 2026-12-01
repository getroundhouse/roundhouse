#[cfg(test)]
mod laws;

mod text;
#[cfg(test)]
use text::breaks_line;
pub use text::{Title, TitleError, TitleSource};
