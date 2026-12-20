//! A file as a commit held it, read a page of lines at a time, which is how a diff shows what git left out of a file
//! too big to send whole.

#[cfg(test)]
mod tests;

mod loading;
pub use loading::{OpenFile, Opening};
