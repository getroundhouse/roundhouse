use std::time::Duration;

use rrpc::{Admission, Error, Result, Update, Watch, decode};

use crate::{Job, JobKind, Run};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase<P, R> {
    #[n(1)]
    Accepted,
    #[n(2)]
    Running(#[n(1)] P),
    #[n(3)]
    Cancelling,
    #[n(4)]
    Finished(#[n(1)] R),
    #[n(5)]
    Cancelled,
    #[n(6)]
    Lost,
}

impl<P, R> Phase<P, R> {
    pub fn active(&self) -> bool {
        matches!(self, Self::Accepted | Self::Running(_) | Self::Cancelling)
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View<P, R> {
    #[n(1)]
    pub revision: u64,
    #[n(2)]
    pub phase: Phase<P, R>,
    #[n(3)]
    pub cancellable: bool,
}

pub type Status<K> = View<<K as JobKind>::Progress, <K as JobKind>::Result>;

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Cancellation {
    #[n(1)]
    Requested,
    #[n(2)]
    CannotCancel,
    #[n(3)]
    AlreadyFinished,
    #[n(4)]
    UnknownOrExpired,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    #[n(1)]
    UnknownOrExpired,
    #[n(2)]
    Denied,
}

// Bound recording the request independently of stopping the execution.
const CANCEL: Duration = Duration::from_secs(5);

#[rrpc::service]
pub trait Jobs {
    #[subscription]
    fn status(run: Run) -> Admission<State<Report, Report>, Refusal>;

    #[subscription]
    fn output(run: Run) -> Admission<Events<Vec<u8>, u64>, Refusal>;

    #[rpc(timeout=CANCEL,retry=safe)]
    fn cancel(run: Run) -> Command<Cancellation>;
}

/// The service can host several kinds. Check the discriminant before decoding the payload.
#[rrpc::message]
pub struct Report {
    #[n(1)]
    pub run: Run,
    #[n(2)]
    pub payload: Vec<u8>,
}

impl Report {
    fn unpack<K: JobKind>(self, job: Job<K>) -> Result<Status<K>> {
        if self.run != job.run() {
            return Err(Error::Malformed);
        }
        decode(&self.payload)
    }
}

pub struct Observation<K> {
    pub(crate) job: Job<K>,
    pub(crate) client: JobsClient,
}

impl<K: JobKind> Observation<K> {
    pub async fn snapshot(self) -> Result<Admission<Status<K>, Refusal>> {
        Ok(match self.client.status(self.job.run()).snapshot().await? {
            Admission::Accepted(report) => Admission::Accepted(report.unpack(self.job)?),
            Admission::Refused(r) => Admission::Refused(r),
        })
    }

    pub async fn watch(self) -> Result<Admission<StatusWatch<K>, Refusal>> {
        Ok(match self.client.status(self.job.run()).watch().await? {
            Admission::Accepted(watch) => {
                if watch.initial.run != self.job.run() {
                    return Err(Error::Malformed);
                }
                let initial = decode(&watch.initial.payload)?;
                Admission::Accepted(StatusWatch { job: self.job, initial, watch: Some(watch) })
            }
            Admission::Refused(r) => Admission::Refused(r),
        })
    }
}

pub struct StatusWatch<K: JobKind> {
    job: Job<K>,
    pub initial: Status<K>,
    watch: Option<Watch<Report, Report>>,
}

impl<K: JobKind> StatusWatch<K> {
    pub async fn next(&mut self) -> Result<Status<K>> {
        loop {
            let update = self.watch.as_mut().ok_or(Error::Disconnected)?.next().await?;
            match update {
                Update::Value(report) | Update::Replace(report) => {
                    let status = report.unpack(self.job);
                    if status.is_err() {
                        self.watch = None;
                    }
                    return status;
                }
                Update::Progress => (),
            }
        }
    }
}
