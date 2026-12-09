/// Which of the two servers the worker answers itself a request is to, each at a separate path, so an agent sees two
/// servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Served {
    /// [`protocol::worker::TOOLS_SERVER`].
    Roundhouse,
    /// [`protocol::worker::BROWSER_SERVER`], which only an agent launched while the hub's browser is on is given.
    Browser,
}

impl Served {
    pub(in super::super) fn name(self) -> &'static str {
        match self {
            Served::Roundhouse => protocol::worker::TOOLS_SERVER,
            Served::Browser => protocol::worker::BROWSER_SERVER,
        }
    }
}
