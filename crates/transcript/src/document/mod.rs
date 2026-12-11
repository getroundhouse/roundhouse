//! Drawn as the chat draws its Markdown, so a document can't end the app with a text the kit's parser panics on, and it
//! selects, copies and reads as a reply does. `docs/decisions/transcript-keeps-its-texts.md` has why the chat's
//! Markdown is drawn this way.

mod block;
mod cells;
mod changes;
mod tables;
#[cfg(test)]
mod tests;
mod view;

pub(crate) use block::BlockShape;
pub use block::{ChangedBlock, added_block, removed_block};
pub use view::Document;
