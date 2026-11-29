//! Restarting the hub, across a real break or to finish an update, and the app, to install one. Each can lose
//! something, agents that stop or what's typed and not sent, so each says what first. Restarting the hub now asks in a
//! dialog, since it stops agents, and restarting the app in the card at the bottom of the sidebar.

mod asking;

mod said;
pub(super) use said::{left_running_note, restart_note, stopping_note, unsent_note};

mod older_hub;
#[cfg(any(test, feature = "testing"))]
pub(super) use older_hub::LOOK_AGAIN;
pub use older_hub::UpdateQuestion;
pub(super) use older_hub::{Looking, OlderHub};
