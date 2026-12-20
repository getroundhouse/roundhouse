//! Hub connections, including the choice of GitHub login for Local workspaces.
mod adding;
mod diagnostics;
mod feedback;
mod general;
mod management;
mod page;
mod selection;
mod sizes;
mod storage;

pub(super) use feedback::Feedback;
pub(super) use page::page;

use super::{Asking, provider_rows};
