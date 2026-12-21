//! Highlights code in Visual Studio's Dark+, with each of its colours taken from the role that stands for it in
//! `look::Colors`.

mod colors;
mod grammars;
mod languages;
mod spans;

pub use languages::language;
pub(crate) use spans::code_block;
pub use spans::{Spans, highlight, highlight_file, preload_highlighting, try_highlight};
