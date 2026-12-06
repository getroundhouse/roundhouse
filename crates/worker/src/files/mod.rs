mod pages;
mod patch;

pub(crate) use pages::{open_at, pages};
pub(crate) use patch::patch;

#[cfg(test)]
mod tests;

mod contents;
mod range;

use crate::worktree_file::relative;
#[cfg(test)]
use contents::{MAX_FILES, bounded, list_up_to, read_folder_up_to};
use contents::{MAX_TEXT_BYTES, SNIFF_BYTES};
pub(crate) use contents::{list, read, read_at, read_folder};
pub(crate) use range::read_range;
