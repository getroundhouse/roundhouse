//! Finding walks a row as [`super::render_row`] draws it, with every block open, since finding opens what a match is
//! in.
//!
//! What's counted is what's drawn, but not what the app writes itself, such as how many lines a read sent back. What
//! asks the person something and the end of the chat aren't found. A test in the desktop app's gallery checks that what
//! each kind of call draws is what's counted here.

#[cfg(test)]
mod tests;

mod collecting;
pub(in crate::rows) use collecting::Gather;
#[cfg(test)]
pub(crate) use collecting::count;
pub(crate) use collecting::{Found, in_message, of_row, rows_drawing, rows_to_count};
