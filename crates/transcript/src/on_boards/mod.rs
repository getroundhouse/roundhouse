//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

mod background;
mod chat;
mod turn;

pub use background::{Background, background};
pub use chat::{allow_app, failed_step, from_a_chat, refused_step, working, yours};
pub use turn::{Turn, models_in_turn, rerouted};
