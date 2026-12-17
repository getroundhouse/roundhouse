//! Hub connections, with local GitHub and SSH diagnostics on the Local provider.
mod adding;
mod diagnostics;
mod feedback;
mod general;
mod management;
mod page;
mod selection;
mod sizes;

pub(super) use feedback::Feedback;
pub(super) use page::page;

use super::{Asking, provider_rows};
