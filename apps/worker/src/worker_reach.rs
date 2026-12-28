use crate::worker_role::Dial;

#[derive(clap::Args)]
pub(crate) struct WorkerReach {
    /// Dial the hub with the ticket its provider was given, and again whenever the connection drops, so it can
    /// outlive its hub. `-` reads it from stdin, which no other user on the machine can, as they can a process's
    /// arguments.
    #[arg(long)]
    ticket: String,
    /// The UDP port to dial from, such as one forwarded into the machine the worker runs on. Any, without it.
    #[arg(long)]
    port: Option<u16>,
    /// An address the hub can reach the worker at directly, such as the far end of that forwarded port.
    #[arg(long)]
    advertise: Option<std::net::SocketAddr>,
    /// Where the hub writes where its loopback endpoint is now, which the worker reads once a dial has failed, to find
    /// a hub that came back on another port. Its key has to be the ticket's. Given by the local provider.
    #[arg(long)]
    hub_address_file: Option<std::path::PathBuf>,
}

impl WorkerReach {
    /// `detach` is the log of a worker this starts detached, rather than running it.
    pub(crate) fn dial(self, detach: Option<std::path::PathBuf>) -> Dial {
        let Self { ticket, port, advertise, hub_address_file } = self;
        Dial { ticket: ticket.into(), port, advertise, hub_address_file, detach }
    }
}
