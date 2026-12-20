//! Each restart can lose something, agents that stop or what's typed and not sent, so each says what first.

mod asking;

mod said;
pub(super) use said::{left_running_note, stopping_note, unsent_note};

mod older_hub;
pub use older_hub::UpdateQuestion;
