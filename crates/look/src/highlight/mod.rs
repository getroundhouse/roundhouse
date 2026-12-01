//! Syntax highlighting for the diff, the transcript's tool calls and the code blocks of every text the kit draws, with
//! Tree-sitter through `gpui-kit`, in Visual Studio's Dark+ with each of its colours taken from the role that stands
//! for it in `look::Colors`.

mod colors;
mod grammars;
mod languages;
mod spans;

pub use languages::language;
pub(crate) use spans::code_block;
pub use spans::{Spans, highlight, preload_highlighting, try_highlight};
