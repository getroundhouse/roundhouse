use rrpc_jobs::{Cancellable, Job, JobKind};

use super::CommandResult;

/// The result if ready, or the job to watch. The hub assigns the job ID before calling so it can check the
/// outcome after a timeout or disconnect.
#[rrpc::message]
#[must_use]
pub enum JobReply<R, H> {
    #[n(1)]
    Finished(#[n(1)] R),
    #[n(2)]
    Started(#[n(1)] H),
}

pub type Submission<K> = JobReply<<K as JobKind>::Result, Job<K>>;

pub enum ClientCommand {}

impl JobKind for ClientCommand {
    type Progress = ();
    type Result = CommandResult;

    const KIND: &'static str = "client_command";
}

impl Cancellable for ClientCommand {}
