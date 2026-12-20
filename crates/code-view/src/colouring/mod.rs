//! A text's colours, worked out off the main thread with `look`'s highlighting, which maps each capture to its
//! colour, and given to the editor through its highlighter, which asks only for the lines in view.

#[cfg(test)]
mod tests;

mod coloured;
mod highlighter;
pub(crate) use coloured::Coloured;
pub(crate) use highlighter::highlighter_of;
