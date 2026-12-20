//! How a provider's program is started: which program it is, and what the hub holds of it once it runs.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use process::Environment;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::child_process;
use crate::child_process::{ChildProcess, Spawned, Stderr};
use crate::published_providers::PublishedProviders;

#[derive(Clone)]
pub(crate) struct ProviderCommand {
    pub program: Program,
    pub args: Vec<String>,
}

/// Which program a provider's is.
#[derive(Clone)]
pub(crate) enum Program {
    /// The one at a path its entry names, which whoever set the hub up keeps current.
    At(String),
    /// The newest one published under a name that this hub can speak to, which the hub fetches.
    Published { name: String, providers: Arc<PublishedProviders> },
}

impl Program {
    async fn path(&self, protocol: Protocol) -> io::Result<String> {
        match self {
            Self::At(path) => Ok(path.clone()),
            Self::Published { name, providers } => {
                let program = providers.program(name, protocol.version()).await.map_err(io::Error::other)?;
                Ok(program.to_string_lossy().into_owned())
            }
        }
    }
}

/// The launcher chooses the protocol before the first byte on either pipe.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocol {
    One,
    Two,
}

impl Protocol {
    fn version(self) -> u32 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }
}

pub(crate) struct Opened {
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    pub writer: Box<dyn AsyncWrite + Send + Unpin>,
    pub process: Option<ChildProcess>,
}

/// Tests can supply the same pipes without starting a process.
pub(crate) struct Open {
    pub(super) protocol: Protocol,
    launch: Box<dyn Fn(Option<Instant>) -> Opening + Send + Sync>,
}

impl Open {
    pub(super) fn new(protocol: Protocol, launch: impl Fn(Option<Instant>) -> Opening + Send + Sync + 'static) -> Self {
        Self { protocol, launch: Box::new(launch) }
    }

    pub(super) async fn start(&self, deadline: Option<Instant>) -> io::Result<Opened> {
        check_deadline(deadline)?;
        (self.launch)(deadline).await
    }
}

// The connection lock and the published program lookup can each finish on the timeout's last poll.
fn check_deadline(deadline: Option<Instant>) -> io::Result<()> {
    if deadline.is_some_and(|end| tokio::time::Instant::now().into_std() >= end) {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(())
}

/// Starting a published provider waits on the hub looking for the newest.
pub(crate) type Opening = Pin<Box<dyn Future<Output = io::Result<Opened>> + Send>>;

/// What it writes to stderr goes to the hub's stderr.
pub(crate) fn process(command: ProviderCommand, protocol: Protocol, environment: Environment) -> Open {
    Open::new(protocol, move |deadline| {
        let (command, environment) = (command.clone(), environment.clone());
        Box::pin(async move {
            let program = command.program.path(protocol).await?;
            check_deadline(deadline)?;
            let Spawned { process, reader, writer } =
                child_process::spawn_in(&program, &command.args, &environment, Stderr::Hubs)?;
            Ok(Opened { reader, writer, process: Some(process) })
        })
    })
}

#[cfg(test)]
pub(super) fn in_memory<F, Fut>(protocol: Protocol, opens: Arc<std::sync::atomic::AtomicUsize>, serves: F) -> Open
where
    F: Fn(usize, tokio::io::DuplexStream) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    Open::new(protocol, move |_| {
        let (hub_end, provider_end) = tokio::io::duplex(64 * 1024);
        tokio::spawn(serves(opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst), provider_end));
        let (reader, writer) = tokio::io::split(hub_end);
        let opened = Opened { reader: Box::new(reader), writer: Box::new(writer), process: None };
        Box::pin(async move { io::Result::Ok(opened) })
    })
}
