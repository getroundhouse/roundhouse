/// Which of the servers the worker answers itself a request is to, each at a separate path, so an agent sees each as a
/// separate server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Served {
    /// [`protocol::worker::TOOLS_SERVER`].
    Roundhouse,
    /// [`protocol::worker::BROWSER_SERVER`], which only an agent launched while the hub's browser is on is given.
    Browser,
    /// [`protocol::worker::COMPUTER_SERVER`], whose tools use the apps on the worker's machine, which only an agent
    /// launched while computer use is on is given.
    Computer,
}

impl Served {
    pub(in super::super) fn name(self) -> &'static str {
        match self {
            Served::Roundhouse => protocol::worker::TOOLS_SERVER,
            Served::Browser => protocol::worker::BROWSER_SERVER,
            Served::Computer => protocol::worker::COMPUTER_SERVER,
        }
    }
}
