//! What the agent is writing and the prompts are drawn through `crate::texts` at the end of the chat, so they're
//! selected with the rest. Once recorded, each is drawn in its record's row from what it was parsed as, and a reply
//! parsed from near its end is parsed whole there, once.

mod background;
mod ending;
mod expansion;
mod follow_chips;
mod following;
mod groups;
pub(crate) use background::{BackgroundLine, said};
pub(crate) use ending::working_line_of;
pub(super) use ending::{EndOfChat, Waiting, render_tail, waiting};
use ending::{clipped, tail_line};
pub(crate) use follow_chips::FollowChip;
pub use following::{FollowLine, follow_line};
pub(crate) use groups::{BackgroundRow, Preview, grouped_rows, mark};
