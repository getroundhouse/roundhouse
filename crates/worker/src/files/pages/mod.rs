//! A file as a commit held it, read a page of lines at a time so one too big to send whole can still be shown. Each
//! read streams the file from git, and nothing is kept between reads.

#[cfg(test)]
use super::MAX_TEXT_BYTES;

#[cfg(test)]
mod tests;

mod paging;
#[cfg(test)]
use paging::{LINE_BYTES, Limits, PAGE_LINES, Paging, Reads, Wanted};
pub(crate) use paging::{open_at, pages};
