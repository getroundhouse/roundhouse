use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::computer::{ClientCommand, CommandResult, JobReply, Submission};
use rrpc::{Admission, Error, Feed, Result};
use rrpc_jobs::{Access, Cancellation, Job, Ledger, Phase, Recovery, Refusal, Report, Run, Start};
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

pub(crate) type StatusFeed = Admission<Feed<Report, Report>, Refusal>;

/// Longer than any work here takes, since each executor ends its own at its limit.
const DEADLINE: Duration = Duration::from_hours(1);

/// How long a finished job's result is kept, in case the hub missed it.
pub(crate) const KEPT: Duration = Duration::from_mins(15);

/// Each job this process was given, and its result until [`KEPT`] after it ends. A job sent again finds the first one,
/// so nothing is done twice.
pub(crate) struct Table {
    epoch: Instant,
    /// The most memory finished results take together, after which the oldest go early.
    max_bytes: usize,
    state: Mutex<State>,
    changes: watch::Sender<()>,
}

struct State {
    ledger: Ledger<ClientCommand>,
    given: HashMap<[u8; 16], Given>,
    /// In the order they ended, with their sizes.
    finished: VecDeque<([u8; 16], usize)>,
}

struct Given {
    request: Uuid,
    cancel: watch::Sender<bool>,
}

/// Turns true once the job is asked to stop.
pub(crate) struct Cancelled(watch::Receiver<bool>);

impl Cancelled {
    pub(crate) fn now(&self) -> bool {
        *self.0.borrow()
    }

    pub(crate) async fn requested(&mut self) {
        if self.0.wait_for(|cancelled| *cancelled).await.is_err() {
            // Nothing can cancel it once the table has gone, so its work runs on.
            std::future::pending::<()>().await;
        }
    }
}

impl Table {
    pub(crate) fn new(max_bytes: usize) -> Arc<Self> {
        let mut ledger = Ledger::default();
        ledger.set_retention(KEPT);
        let state = State { ledger, given: HashMap::new(), finished: VecDeque::new() };
        Arc::new(Self { epoch: Instant::now(), max_bytes, state: Mutex::new(state), changes: watch::Sender::new(()) })
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub(crate) fn known(&self, job: Job<ClientCommand>, request: Uuid) -> Result<bool> {
        let mut state = self.state.lock();
        state.expire(self.now_ms());
        state.known(job, request)
    }

    #[cfg(test)]
    pub(crate) fn under_way(&self) -> usize {
        let state = self.state.lock();
        state.given.len() - state.finished.len()
    }

    /// Starts `work`, unless this job was given before. One given before with another `request` is
    /// [`Error::Conflict`], since an approval covers one request. The job can be cancelled as soon as it is registered.
    pub(crate) fn submit<W>(
        self: &Arc<Self>,
        job: Job<ClientCommand>,
        request: Uuid,
        work: impl FnOnce(Cancelled) -> W + Send + 'static,
    ) -> Result<()>
    where
        W: Future<Output = CommandResult> + Send + 'static,
    {
        let now_ms = self.now_ms();
        let id = job.run().id;
        let mut state = self.state.lock();
        state.expire(now_ms);
        if state.known(job, request)? {
            return Ok(());
        }
        let deadline_ms = now_ms.saturating_add(u64::try_from(DEADLINE.as_millis()).unwrap_or(u64::MAX));
        let start = Start { job, exclusive: None, deadline_ms, recovery: Recovery::MarkLost };
        let _ = state.ledger.admit(start, now_ms)?;
        state.ledger.stoppable(job, true)?;
        let (cancel, cancelled) = watch::channel(false);
        state.given.insert(id, Given { request, cancel });
        drop(state);
        let table = Arc::clone(self);
        // The table owns the work through disconnects. The command ends by itself, is stopped or times out.
        tokio::spawn(async move {
            table.finish(job, work(Cancelled(cancelled)).await);
            let expiring = Arc::downgrade(&table);
            drop(table);
            expire_once_kept(expiring).await;
        });
        Ok(())
    }

    pub(crate) fn started(&self, job: Job<ClientCommand>) {
        // A stop can already be recorded, in which case the job stays in Cancelling.
        if self.state.lock().ledger.progress(job, (), self.now_ms()).is_ok() {
            self.changes.send_replace(());
        }
    }

    fn finish(&self, job: Job<ClientCommand>, result: CommandResult) {
        let size = rrpc::encode(&result).map_or(0, |bytes| bytes.len());
        let mut state = self.state.lock();
        if state.ledger.finish(job, result, self.now_ms()).is_ok() {
            state.finished.push_back((job.run().id, size));
        }
        state.keep_within(self.max_bytes);
        drop(state);
        self.changes.send_replace(());
    }

    /// The job's result if it ends within `within`, or `None` if it's still running. A job this doesn't have is
    /// [`Error::Unavailable`].
    pub(crate) async fn result(&self, job: Job<ClientCommand>, within: Duration) -> Result<Option<CommandResult>> {
        let mut changes = self.changes.subscribe();
        let ended = async {
            loop {
                if let Some(result) = self.ended(job)? {
                    return Ok(result);
                }
                changes.changed().await.map_err(|_| Error::Disconnected)?;
            }
        };
        tokio::time::timeout(within, ended).await.map_or(Ok(None), |result| result.map(Some))
    }

    fn ended(&self, job: Job<ClientCommand>) -> Result<Option<CommandResult>> {
        let mut state = self.state.lock();
        state.expire(self.now_ms());
        match state.ledger.status(job, Access::Controller)?.phase {
            Phase::Finished(result) => Ok(Some(result)),
            Phase::Accepted | Phase::Running(()) | Phase::Cancelling => Ok(None),
            Phase::Cancelled | Phase::Lost => Err(Error::Unavailable),
        }
    }

    /// The result, if it's ready in time for the reply, or else the job to watch for it.
    pub(crate) async fn reply(&self, job: Job<ClientCommand>, within: Duration) -> Result<Submission<ClientCommand>> {
        Ok(self.result(job, within).await?.map_or(JobReply::Started(job), JobReply::Finished))
    }

    pub(crate) fn status_feed(self: &Arc<Self>, run: &Run) -> Result<StatusFeed> {
        let mut state = self.state.lock();
        state.expire(self.now_ms());
        let Ok(job) = state.ledger.lookup(run) else {
            return Ok(Admission::Refused(Refusal::UnknownOrExpired));
        };
        let report = state.ledger.report(run, Access::Controller)?;
        let seen = state.ledger.status(job, Access::Controller)?.revision;
        let watching = Arc::new(tokio::sync::Mutex::new((self.changes.subscribe(), seen)));
        drop(state);
        let table = Arc::clone(self);
        Ok(Admission::Accepted(Feed::new(report, seen).follow(move || {
            let (watching, table) = (Arc::clone(&watching), Arc::clone(&table));
            async move {
                let mut watching = watching.lock().await;
                loop {
                    watching.0.changed().await.map_err(|_| Error::Disconnected)?;
                    let state = table.state.lock();
                    let revision = state.ledger.status(job, Access::Controller)?.revision;
                    if revision != watching.1 {
                        watching.1 = revision;
                        let value = state.ledger.report(&job.run(), Access::Controller)?;
                        return Ok(rrpc::Change::Value { value, through: revision });
                    }
                }
            }
        })))
    }
}

/// Lets a result go on time even if nothing asks the table for anything again.
#[expect(clippy::disallowed_methods, reason = "a result is kept for this long")]
async fn expire_once_kept(table: Weak<Table>) {
    tokio::time::sleep(KEPT).await;
    if let Some(table) = table.upgrade() {
        table.state.lock().expire(table.now_ms());
    }
}

impl Table {
    pub(crate) fn cancel(&self, run: &Run) -> Result<Cancellation> {
        let mut state = self.state.lock();
        let Ok(job) = state.ledger.lookup(run) else {
            return Ok(Cancellation::UnknownOrExpired);
        };
        let cancellation = state.ledger.cancel(job, Access::Controller)?;
        if cancellation == Cancellation::Requested
            && let Some(given) = state.given.get(&run.id)
        {
            given.cancel.send_replace(true);
        }
        drop(state);
        self.changes.send_replace(());
        Ok(cancellation)
    }

    pub(crate) fn cancel_all(&self) {
        let running: Vec<Run> = self
            .state
            .lock()
            .given
            .iter()
            .filter(|(_, given)| given.cancel.receiver_count() != 0)
            .map(|(id, _)| Job::<ClientCommand>::from_id(*id).run())
            .collect();
        for run in running {
            // One that has ended has nothing to stop.
            let _ = self.cancel(&run);
        }
    }
}

impl State {
    fn known(&self, job: Job<ClientCommand>, request: Uuid) -> Result<bool> {
        match self.given.get(&job.run().id) {
            Some(given) if given.request != request => Err(Error::Conflict),
            given => Ok(given.is_some()),
        }
    }

    fn expire(&mut self, now_ms: u64) {
        for job in self.ledger.expire(now_ms) {
            self.forget(job.run().id);
        }
    }

    fn forget(&mut self, id: [u8; 16]) {
        self.given.remove(&id);
        self.finished.retain(|(finished, _)| *finished != id);
    }

    fn keep_within(&mut self, max_bytes: usize) {
        while self.finished.iter().map(|(_, size)| size).sum::<usize>() > max_bytes
            && let Some((oldest, _)) = self.finished.pop_front()
        {
            self.ledger.retire(Job::from_id(oldest));
            self.given.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::computer::{End, Output};

    use super::*;

    const ENOUGH: Duration = Duration::from_secs(30);

    fn printed(stdout: Vec<u8>) -> CommandResult {
        let stderr = Output::new(Vec::new());
        CommandResult { end: End::Exit(0), stdout: Output::new(stdout), stderr, truncated: false }
    }

    /// Reads what's held without asking the table for anything, which would expire it.
    #[expect(clippy::disallowed_methods, reason = "moves the paused clock past how long a result is kept")]
    #[tokio::test(start_paused = true)]
    async fn a_result_goes_after_a_while_with_nobody_asking() {
        let table = Table::new(usize::MAX);
        let job = Job::from_id([1; 16]);
        let held = || {
            let state = table.state.lock();
            (state.ledger.lookup(&job.run()).is_ok(), state.given.len(), state.finished.len())
        };
        table.submit(job, Uuid::nil(), |_| async { printed(vec![1]) }).unwrap();
        table.result(job, ENOUGH).await.unwrap().unwrap();

        tokio::time::sleep(KEPT.saturating_sub(Duration::from_secs(1))).await;
        let kept = held();
        tokio::time::sleep(Duration::from_secs(2)).await;

        assert_eq!(kept, (true, 1, 1));
        assert_eq!(held(), (false, 0, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_result_past_its_time_cant_be_read_even_before_its_gone() {
        let table = Table::new(usize::MAX);
        let job = Job::from_id([1; 16]);
        table.submit(job, Uuid::nil(), |_| async { printed(vec![1]) }).unwrap();
        table.result(job, ENOUGH).await.unwrap().unwrap();

        // The clock moves on the first poll, before the table's own timer has a turn.
        tokio::select! {
            biased;
            () = tokio::time::advance(KEPT) => {}
            () = std::future::ready(()) => {}
        }

        assert!(matches!(table.ended(job), Err(Error::Unavailable)));
    }

    #[tokio::test]
    async fn the_oldest_results_go_once_they_take_too_much_memory() {
        let table = Table::new(250);
        let job = |n| Job::from_id([n; 16]);
        for n in 1..=3 {
            table.submit(job(n), Uuid::nil(), move |_| async move { printed(vec![n; 100]) }).unwrap();
            table.result(job(n), ENOUGH).await.unwrap().unwrap();
        }

        let first = table.result(job(1), ENOUGH).await;
        let kept = [table.result(job(2), ENOUGH).await, table.result(job(3), ENOUGH).await];
        let feed = table.status_feed(&job(1).run()).unwrap();

        assert!(matches!(first, Err(Error::Unavailable)));
        assert!(kept.iter().all(|result| matches!(result, Ok(Some(_)))), "{kept:?}");
        assert!(matches!(feed, Admission::Refused(Refusal::UnknownOrExpired)));
        assert!(!table.known(job(1), Uuid::nil()).unwrap());
    }
}
