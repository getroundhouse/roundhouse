use std::collections::BTreeMap;
use std::time::Duration;

use rrpc::{Error, Result, encode};

use crate::{Cancellable, Cancellation, Job, JobKind, Phase, Report, Run, Status, View};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Controller,
    Observer,
}

#[rrpc::message]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    #[n(1)]
    Resume,
    #[n(2)]
    MarkLost,
}

pub struct Start<K> {
    pub job: Job<K>,
    pub exclusive: Option<Vec<u8>>,
    pub deadline_ms: u64,
    pub recovery: Recovery,
}

#[must_use]
pub enum Admission<K> {
    Started(Job<K>),
    Existing(Job<K>),
}

#[rrpc::message]
struct Record<P, R> {
    #[n(1)]
    phase: Phase<P, R>,
    #[n(2)]
    revision: u64,
    #[n(3)]
    exclusive: Option<Vec<u8>>,
    #[n(4)]
    deadline_ms: u64,
    #[n(5)]
    recovery: Recovery,
    #[n(6)]
    stoppable: bool,
    #[n(7)]
    retain_until_ms: u64,
}

impl<P, R> Record<P, R> {
    fn transition(&mut self, phase: Phase<P, R>) -> Result<()> {
        if !self.phase.active() {
            return Err(Error::Conflict);
        }
        self.revision = self.revision.checked_add(1).ok_or(Error::Internal)?;
        self.phase = phase;
        Ok(())
    }

    fn complete(&mut self, phase: Phase<P, R>, retain_until_ms: u64) -> Result<()> {
        self.transition(phase)?;
        self.retain_until_ms = retain_until_ms;
        Ok(())
    }

    fn can_stop(&self, access: Access) -> bool {
        self.stoppable && access == Access::Controller && matches!(self.phase, Phase::Accepted | Phase::Running(_))
    }
}

#[rrpc::message]
struct Records<P, R> {
    #[n(1)]
    kind: String,
    #[n(2)]
    runs: BTreeMap<[u8; 16], Record<P, R>>,
    #[n(3)]
    retention_ms: u64,
}

pub struct Ledger<K: JobKind>(Records<K::Progress, K::Result>);

impl<K: JobKind> Default for Ledger<K> {
    fn default() -> Self {
        Self(Records { kind: K::KIND.to_owned(), runs: BTreeMap::new(), retention_ms: 15 * 60 * 1000 })
    }
}

impl<K: JobKind> Ledger<K> {
    /// Applies to subsequent completions. Existing results keep their expiry.
    pub fn set_retention(&mut self, duration: Duration) {
        self.0.retention_ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
    }

    fn expiry(&self, now_ms: u64) -> u64 {
        now_ms.saturating_add(self.0.retention_ms)
    }

    pub fn save(&self) -> Result<Vec<u8>> {
        encode(&self.0)
    }

    pub fn load(bytes: &[u8]) -> Result<Self> {
        let records: Records<K::Progress, K::Result> = rrpc::decode(bytes)?;
        if records.kind != K::KIND {
            return Err(Error::Conflict);
        }
        Ok(Self(records))
    }

    /// A recorded job ID gives `Error::Conflict`. A fresh ID with the same exclusivity key
    /// as an active job gives `Admission::Existing` with the active job's handle.
    pub fn admit(&mut self, start: Start<K>, now_ms: u64) -> Result<Admission<K>> {
        if start.deadline_ms <= now_ms {
            return Err(Error::Expired);
        }
        if self.0.runs.contains_key(&start.job.id) {
            return Err(Error::Conflict);
        }
        if start.exclusive.is_some()
            && let Some((id, _)) = self.0.runs.iter().find(|(_, r)| r.phase.active() && r.exclusive == start.exclusive)
        {
            return Ok(Admission::Existing(Job::from_id(*id)));
        }
        self.0.runs.insert(
            start.job.id,
            Record {
                phase: Phase::Accepted,
                revision: 1,
                exclusive: start.exclusive,
                deadline_ms: start.deadline_ms,
                recovery: start.recovery,
                stoppable: false,
                retain_until_ms: 0,
            },
        );
        Ok(Admission::Started(start.job))
    }

    pub fn lookup(&self, run: &Run) -> Result<Job<K>> {
        if run.kind != K::KIND || !self.0.runs.contains_key(&run.id) {
            return Err(Error::Unavailable);
        }
        Ok(Job::from_id(run.id))
    }

    fn record(&mut self, job: Job<K>) -> Result<&mut Record<K::Progress, K::Result>> {
        self.0.runs.get_mut(&job.id).ok_or(Error::Unavailable)
    }

    /// The executor must keep this original absolute deadline when resuming work.
    pub fn deadline_ms(&self, job: Job<K>) -> Result<u64> {
        Ok(self.0.runs.get(&job.id).ok_or(Error::Unavailable)?.deadline_ms)
    }

    pub fn status(&self, job: Job<K>, access: Access) -> Result<Status<K>> {
        let record = self.0.runs.get(&job.id).ok_or(Error::Unavailable)?;
        Ok(View { revision: record.revision, phase: record.phase.clone(), cancellable: record.can_stop(access) })
    }

    pub fn report(&self, run: &Run, access: Access) -> Result<Report> {
        let job = self.lookup(run)?;
        Ok(Report { run: job.run(), payload: encode(self.status(job, access)?)? })
    }

    pub fn progress(&mut self, job: Job<K>, progress: K::Progress, now_ms: u64) -> Result<()> {
        let r = self.record(job)?;
        if now_ms >= r.deadline_ms {
            return Err(Error::Expired);
        }
        if matches!(r.phase, Phase::Cancelling) {
            return Err(Error::Conflict);
        }
        r.transition(Phase::Running(progress))
    }

    pub fn finish(&mut self, job: Job<K>, outcome: K::Result, now_ms: u64) -> Result<()> {
        let until = self.expiry(now_ms);
        self.record(job)?.complete(Phase::Finished(outcome), until)
    }

    /// The executor stops overdue work. A lost result makes no claim about external effects.
    pub fn recover(&mut self, now_ms: u64) -> Result<Vec<Job<K>>> {
        let until = self.expiry(now_ms);
        let mut resume = Vec::new();
        for (id, r) in &mut self.0.runs {
            if !r.phase.active() {
                continue;
            }
            if r.recovery == Recovery::MarkLost || now_ms >= r.deadline_ms {
                r.complete(Phase::Lost, until)?;
            } else {
                resume.push(Job::from_id(*id));
            }
        }
        Ok(resume)
    }

    /// Drop a completed job early, as a service does to stay within its memory limit. An active job stays.
    pub fn retire(&mut self, job: Job<K>) -> bool {
        let done = self.0.runs.get(&job.id).is_some_and(|r| !r.phase.active());
        if done {
            self.0.runs.remove(&job.id);
        }
        done
    }

    /// Return expired jobs so the service can retire their output and private state.
    pub fn expire(&mut self, now_ms: u64) -> Vec<Job<K>> {
        let mut expired = Vec::new();
        self.0.runs.retain(|id, r| {
            let keep = r.phase.active() || r.retain_until_ms > now_ms;
            if !keep {
                expired.push(Job::from_id(*id));
            }
            keep
        });
        expired
    }
}

impl<K: Cancellable> Ledger<K> {
    pub fn stoppable(&mut self, job: Job<K>, possible: bool) -> Result<()> {
        let r = self.record(job)?;
        if !r.phase.active() || matches!(r.phase, Phase::Cancelling) {
            return Err(Error::Conflict);
        }
        if r.stoppable != possible {
            r.revision = r.revision.checked_add(1).ok_or(Error::Internal)?;
            r.stoppable = possible;
        }
        Ok(())
    }

    pub fn cancel(&mut self, job: Job<K>, access: Access) -> Result<Cancellation> {
        let Some(r) = self.0.runs.get_mut(&job.id) else {
            return Ok(Cancellation::UnknownOrExpired);
        };
        if !r.phase.active() {
            return Ok(Cancellation::AlreadyFinished);
        }
        if access == Access::Controller && matches!(r.phase, Phase::Cancelling) {
            return Ok(Cancellation::Requested);
        }
        if !r.can_stop(access) {
            return Ok(Cancellation::CannotCancel);
        }
        r.transition(Phase::Cancelling)?;
        Ok(Cancellation::Requested)
    }

    /// Confirm only after the executor has reconciled effects and completed cleanup.
    pub fn cancelled(&mut self, job: Job<K>, now_ms: u64) -> Result<()> {
        let until = self.expiry(now_ms);
        let r = self.record(job)?;
        if !matches!(r.phase, Phase::Cancelling) {
            return Err(Error::Conflict);
        }
        r.complete(Phase::Cancelled, until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Print;
    impl JobKind for Print {
        type Progress = u8;
        type Result = u64;

        const KIND: &'static str = "print";
    }

    #[test]
    fn the_default_keeps_a_completed_job_for_fifteen_minutes() {
        let mut ledger = Ledger::<Print>::default();
        let job = Job::from_id([4; 16]);
        let start = || Start { job, exclusive: None, deadline_ms: 1000, recovery: Recovery::Resume };
        assert!(matches!(ledger.admit(start(), 0), Ok(Admission::Started(_))));
        assert!(matches!(ledger.admit(start(), 1), Err(Error::Conflict)));
        ledger.finish(job, 42, 100).unwrap();
        ledger.expire(900_099);
        let wrong_kind = Run { kind: "unrelated".into(), ..job.run() };
        assert!(matches!(ledger.lookup(&wrong_kind), Err(Error::Unavailable)));
        assert!(ledger.lookup(&job.run()).is_ok());
        ledger.expire(900_100);
        assert!(matches!(ledger.lookup(&job.run()), Err(Error::Unavailable)));
    }

    #[test]
    fn a_completed_job_can_be_dropped_early_but_an_active_one_cannot() {
        let mut ledger = Ledger::<Print>::default();
        let job = Job::from_id([6; 16]);
        let start = Start { job, exclusive: None, deadline_ms: 1000, recovery: Recovery::MarkLost };
        assert!(matches!(ledger.admit(start, 0), Ok(Admission::Started(_))));

        assert!(!ledger.retire(job));
        ledger.finish(job, 42, 1).unwrap();
        assert!(ledger.retire(job));

        assert!(matches!(ledger.lookup(&job.run()), Err(Error::Unavailable)));
        assert!(!ledger.retire(job));
    }

    #[test]
    fn retention_starts_at_completion_and_survives_a_saved_ledger() {
        let mut ledger = Ledger::<Print>::default();
        let job = Job::from_id([5; 16]);
        let start = Start { job, exclusive: None, deadline_ms: 1000, recovery: Recovery::Resume };
        ledger.set_retention(Duration::from_millis(10));
        assert!(matches!(ledger.admit(start,0),Ok(Admission::Started(accepted)) if accepted.run()==job.run()));
        ledger.expire(100);
        ledger.finish(job, 42, 101).unwrap();
        let mut restored = Ledger::<Print>::load(&ledger.save().unwrap()).unwrap();
        restored.expire(110);
        assert!(matches!(restored.status(job, Access::Observer).unwrap().phase, Phase::Finished(42)));
        restored.expire(111);
        assert!(matches!(restored.lookup(&job.run()), Err(Error::Unavailable)));
    }
}
