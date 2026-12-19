//! When the file tab reads its file again, from what the summary of the workspace's changes says is at its path and
//! the version of what shows, which a read and a save each give.
//!
//! - A summary that isn't known says nothing.
//! - While a read is being merged into what's typed, its version stands in for what shows. The edit owns the pending
//!   read, so replacing the merge also withdraws that version.
//! - Where the summary lists the file with a version and what shows has one, the file is read when the two differ.
//!   Otherwise, as from a worker from before versions, or for a file the summary doesn't list, it's read when what the
//!   summary says is at the path changes. A file the summary lists with no version, which its worker couldn't read, is
//!   read on each summary.
//! - One read is out at a time. A summary that comes meanwhile is weighed once the read lands, and anything else that
//!   asks for a read then reads once more.
//! - A read that lands with another version than the summary's may have found the file in the middle of a write that
//!   ended as the summary says, so it's read once more, once for each summary.
//! - The file is read for a summary or a turn's end only while the tab is in front, and catches up as it comes in
//!   front. What's typed in it reads whenever it needs to, since a save waits for the read.
//! - A turn's end, or the workspace showing again, reads the file only where the summary doesn't vouch for what shows
//!   by its version, as for a file git ignores, which no summary lists.
//! - A link or an edit that leads to a line of the file that shows reads it whatever the summary says, as
//!   [`super::linked_line`] has it.

#[cfg(test)]
mod tests;

mod weighing;
pub(super) use weighing::Following;
