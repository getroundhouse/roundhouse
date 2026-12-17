//! The Worker 7 dialer publishes each admitted link for the worker's tools. Until it can launch
//! agents as in `docs/decisions/worker-tools-over-mcp-http.md`, only the loopback fixture supplies
//! that watch. The ordinary listener still belongs to Worker 6.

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
