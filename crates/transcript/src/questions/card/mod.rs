//! One card per ask. Only Send or Skip submits it. Moving between pages keeps the fields and their selections.

mod draw;
mod field;
mod pages;
#[cfg(test)]
mod tests;

use pages::Page;
pub use pages::{QuestionCard, QuestionEdit, QuestionPages};
