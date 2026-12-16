//! What's wrong that a workspace can't put right itself, in the card its name opens.

#[cfg(test)]
mod tests;

mod drawn;
mod words;

pub(crate) use drawn::{OpenGit, card, drawn, sign};
pub(crate) use words::{Answer, Warning, sentence, separate_sentence};
