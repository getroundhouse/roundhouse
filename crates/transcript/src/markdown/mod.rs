//! Find searches each paragraph, heading, code block and table cell separately.
//! The client checks these leaves against the kit's parser, including its inline objects.

mod blocks;
mod html;
mod images_apart;
mod inline;
mod spaces;

pub use blocks::{unless_it_panics, visit};
pub use images_apart::images_apart;
pub use inline::{ATOM, Chip, Label};
