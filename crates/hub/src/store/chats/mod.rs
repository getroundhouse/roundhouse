#[cfg(test)]
mod tests;

mod chat;
pub(crate) use chat::{Chat, Creation, NewChat};
pub(super) use chat::{ChatColumns, chat_on};
mod closing;
pub(super) use closing::change_closed_on;
mod composer;
#[cfg(any(test, feature = "testing"))]
pub(super) use composer::seed_composer;
mod diagnostics;
mod execution;
pub(crate) use diagnostics::DiagnosticChat;
pub(crate) use execution::PromptTarget;
pub(super) use execution::{capture, set_settings};
mod chat_login;
pub(crate) use chat_login::ChatLogin;
pub(super) use chat_login::{assign_chat_account, chat_login_of, on_the_hubs};

mod reading;
pub(super) use reading::workspace_of;
