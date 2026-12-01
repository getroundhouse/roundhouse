//! Each restart can lose something, agents that stop or what's typed and not sent, so each says what first.

mod asking;

mod said;
pub(super) use said::{left_running_note, restart_note, stopping_note, unsent_note};

mod older_hub;
#[cfg(any(test, feature = "testing"))]
pub(super) use older_hub::LOOK_AGAIN;
pub use older_hub::UpdateQuestion;
pub(super) use older_hub::{Looking, OlderHub};
