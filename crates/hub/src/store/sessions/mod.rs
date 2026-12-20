#[cfg(test)]
use protocol::model::{QueuedPrompt, RunId, SessionStatus};

#[cfg(test)]
use super::{Store, StoreError, lock};

#[cfg(test)]
mod tests;

mod closing;
mod composer;
mod conversations;
mod execution;
pub(super) use execution::{capture, set_settings};
mod session_login;
pub(crate) use session_login::SessionLogin;
pub(super) use session_login::{forgets_cache, on_the_hubs, session_login_of};
mod session_rows;
pub(super) use session_rows::{draft_column, select_chat, session_from_row, session_on, sessions_on};
