//! Hub connections, including whose logins workspaces on Local use.
mod adding;
mod credentials;
mod feedback;
mod general;
mod github;
mod management;
mod page;
mod selection;
mod sizes;
mod storage;

pub(super) use feedback::Feedback;
pub(super) use page::page;

use super::{Asking, provider_rows};
