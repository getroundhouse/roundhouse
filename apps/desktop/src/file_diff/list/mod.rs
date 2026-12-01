//! A comment's row is measured as it's drawn and kept by which comment it is, so it keeps its height when the rows are
//! laid out again, and the list's place is a row and how far into it, so a row above that changes height moves nothing
//! in sight. It's the diff's own rather than GPUI's list, which forgets every height it has when its width changes,
//! and counts a row it hasn't drawn as nothing.

mod element;

mod diff_list;

use diff_list::State;
pub(super) use diff_list::{Code, DiffList, Height, Place};
