//! Find, in the find bar every viewer shows, over the editors' own search: one view's lines, or two side by side,
//! whose matches are stepped through in the order they show in.

mod finder;
mod order;
mod room;
#[cfg(test)]
mod tests;
pub(crate) use finder::{Finder, close_find, find, find_bar, find_next, find_says, text_put};
pub(crate) use room::under_the_bar;
