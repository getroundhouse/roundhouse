//! What the agent is writing and the prompts are drawn through `crate::texts` at the end of the chat, so they're
//! selected with the rest. Once recorded, each is drawn in its record's row from what it was parsed as, and a reply
//! parsed from near its end is parsed whole there, once.

mod background;

mod ending;
pub(crate) use background::in_the_background;
use ending::tail_line;
pub(super) use ending::{EndOfChat, Waiting, render_tail, waiting};
pub(crate) use ending::{clipped, working_line_of};
