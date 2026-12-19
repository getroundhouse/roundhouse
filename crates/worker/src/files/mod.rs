mod pages;
mod patch;

pub(crate) use pages::{open_at, pages};
pub(crate) use patch::patch;

#[cfg(test)]
mod tests;

mod contents;
mod ignored;
mod range;

#[cfg(test)]
use contents::{MAX_IMAGE_BYTES, bounded};
use contents::{SNIFF_BYTES, read};
pub(crate) use contents::{list, read_at, read_folder};
#[cfg(test)]
use ignored::ignored;
pub(crate) use ignored::worktree_file;
use protocol::model::MAX_TEXT_BYTES;
pub(crate) use range::read_range;

use crate::worktree_file::relative;
