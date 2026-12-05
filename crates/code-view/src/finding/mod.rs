//! Find, in the find bar every viewer shows, over the editor's own search.

mod finder;
mod room;
#[cfg(test)]
mod tests;
pub(crate) use finder::Finder;
