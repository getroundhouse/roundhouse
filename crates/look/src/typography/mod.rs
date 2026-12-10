#[cfg(test)]
mod tests;

mod code_lines;
mod styles;
pub use code_lines::CodeLines;
pub use styles::{INLINE_CODE, LIST_ITEM_GAP, MARKDOWN_HEADINGS, PARAGRAPH_GAP, STRONG, Type, Typeset};
pub(crate) use styles::{mono_size, rem, typeset_at};
