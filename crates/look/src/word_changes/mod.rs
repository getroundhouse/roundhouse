//! A run of removed lines and the run of added lines that took its place are compared as one text, so words that only
//! moved to another line, as when a paragraph is wrapped again, aren't marked. Comparing line by line would mark those,
//! and match common words between lines that aren't related.

#[cfg(test)]
use std::ops::Range;

#[cfg(test)]
mod laws;
mod split;
#[cfg(test)]
mod tests;

mod compare;

pub use compare::{Diffed, LineChange, WordStretch, word_changes, word_stretches};
#[cfg(test)]
use compare::{compared, shared_start};
