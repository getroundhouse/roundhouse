use std::time::Duration;

use rrpc::minicbor::bytes::ByteVec;

use super::AbsolutePath;

/// Kept of each stream. A command can print more, and the end is what says how it went.
pub const MAX_OUTPUT_BYTES: usize = 128 * 1024;
pub const MAX_COMMAND_BYTES: usize = 64 * 1024;
/// The client ends a command still running after this.
pub const MAX_COMMAND_TIME: Duration = Duration::from_mins(30);

/// Exactly what runs. **Run once** covers this and nothing else.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    #[n(1)]
    pub command: String,
    #[n(2)]
    pub cwd: AbsolutePath,
}

/// Debug output gives only its size, since it can hold secrets.
#[rrpc::message(transparent)]
#[derive(Clone, PartialEq, Eq)]
pub struct Output(ByteVec);

impl Output {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes.into())
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Output({} bytes)", self.0.len())
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandResult {
    #[n(1)]
    pub end: End,
    #[n(2)]
    pub stdout: Output,
    #[n(3)]
    pub stderr: Output,
    /// The start of either stream was dropped.
    #[n(4)]
    pub truncated: bool,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    #[n(1)]
    Exit(#[n(1)] i32),
    #[n(2)]
    Signalled,
    #[n(3)]
    TimedOut,
    #[n(4)]
    LaunchFailed(#[n(1)] String),
    #[n(5)]
    Unknown,
}
