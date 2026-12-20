mod pages;
mod patch;

pub(crate) use pages::{open_at, pages};
pub(crate) use patch::patch;

#[cfg(test)]
mod tests;

mod contents;
mod ignored;
mod range;

use contents::SNIFF_BYTES;
#[cfg(test)]
use contents::{MAX_IMAGE_BYTES, bounded};
pub(crate) use contents::{list, read, read_at, read_folder};
#[cfg(test)]
use ignored::ignored;
pub(crate) use ignored::worktree_file;
use protocol::model::MAX_TEXT_BYTES;
pub(crate) use range::read_range;

use crate::worktree_file::relative;
