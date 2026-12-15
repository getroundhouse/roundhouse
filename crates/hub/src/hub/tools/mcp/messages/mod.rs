//! An agent can steer another chat or leave a prompt for its next turn. Both go through the queue
//! so an approval, a held queue or a hub restart can delay delivery without losing the message.

mod calls;
mod delivery;
mod schemas;

pub(super) use calls::{CHANGE, PROMPT, answer, args, change, chat_link, other_chat, prompt, target};
pub(super) use schemas::definitions;
