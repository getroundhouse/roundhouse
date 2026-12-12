//! How a provider's adapter is started: which program it is, and what the hub holds of it once it runs.

use std::io;
use std::pin::Pin;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::child_process;
use crate::child_process::{ChildProcess, Spawned, Stderr};
use crate::machine_environment::MachineEnvironment;
use crate::published_providers::PublishedProviders;

#[derive(Clone)]
pub(crate) struct AdapterCommand {
    pub program: Program,
    pub args: Vec<String>,
}

/// Which program is a provider's adapter.
#[derive(Clone)]
pub(crate) enum Program {
    /// The one at a path its entry names, which whoever set the hub up keeps current.
    At(String),
    /// The newest one published under a name that this hub can speak to, which the hub fetches.
    Published { name: String, providers: Arc<PublishedProviders> },
}

impl Program {
    async fn path(&self) -> io::Result<String> {
        match self {
            Self::At(path) => Ok(path.clone()),
            Self::Published { name, providers } => {
                let program = providers.program(name).await.map_err(io::Error::other)?;
                Ok(program.to_string_lossy().into_owned())
            }
        }
    }
}

/// An adapter in a test has no process.
pub(crate) struct Opened {
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    pub writer: Box<dyn AsyncWrite + Send + Unpin>,
    pub process: Option<ChildProcess>,
}

/// A process for real, and something in-process in tests.
pub(crate) type Open = Box<dyn Fn() -> Opening + Send + Sync>;

/// Starting a published provider waits on the hub looking for the newest.
pub(crate) type Opening = Pin<Box<dyn Future<Output = io::Result<Opened>> + Send>>;

/// What it writes to stderr goes to the hub's stderr.
pub(crate) fn process(command: AdapterCommand, machine: MachineEnvironment) -> Open {
    Box::new(move || {
        let (command, machine) = (command.clone(), machine.clone());
        Box::pin(async move {
            let program = command.program.path().await?;
            let Spawned { process, reader, writer } =
                child_process::spawn(&program, &command.args, &[], &machine, Stderr::Hubs)?;
            Ok(Opened { reader, writer, process: Some(process) })
        })
    })
}
