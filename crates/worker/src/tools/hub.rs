use std::sync::Arc;

use tokio::sync::watch;

use crate::HubLinkV7;
use crate::asks::Asks;

/// Bind each request before reading its body. A redial can serve the next request.
pub(crate) trait ToolHub: Send + Sync + 'static {
    fn for_request(&self) -> Link<'_>;
}

pub(crate) enum Link<'a> {
    Six(&'a Asks),
    Seven(Option<HubLinkV7>),
}

impl ToolHub for Arc<Asks> {
    fn for_request(&self) -> Link<'_> {
        Link::Six(self)
    }
}

impl ToolHub for watch::Receiver<Option<HubLinkV7>> {
    fn for_request(&self) -> Link<'_> {
        Link::Seven(self.borrow().clone())
    }
}
