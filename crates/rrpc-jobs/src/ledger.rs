use std::collections::BTreeMap;
use std::marker::PhantomData;

use rrpc::{Error, RETENTION, Result, encode};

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

pub struct Start {
    pub id: [u8; 16],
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
    fn transition(&mut self, phase: Phase<P, R>, now_ms: u64) -> Result<()> {
        if !self.phase.active() {
            return Err(Error::Conflict);
        }
        self.revision = self.revision.checked_add(1).ok_or(Error::Internal)?;
        if !phase.active() {
            self.retain_until_ms = self.retain_until_ms.max(now_ms.saturating_add(RETENTION.as_secs() * 1000));
        }
        self.phase = phase;
        Ok(())
    }

    fn can_stop(&self, access: Access) -> bool {
        self.stoppable && access == Access::Controller && matches!(self.phase, Phase::Accepted | Phase::Running(_))
    }
}

/// Persist the ledger with the service's admission and receipt before dispatch.
/// Calls mutate transaction-local state. Publish status after committing it.
#[rrpc::message]
struct Records<P, R> {
    #[n(1)]
    kind: String,
    #[n(2)]
    runs: BTreeMap<[u8; 16], Record<P, R>>,
}

pub struct Ledger<K: JobKind>(Records<K::Progress, K::Result>);

impl<K: JobKind> Default for Ledger<K> {
    fn default() -> Self {
        Self(Records { kind: K::KIND.to_owned(), runs: BTreeMap::new() })
    }
}

impl<K: JobKind> Ledger<K> {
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

    pub fn admit(&mut self, start: Start, now_ms: u64) -> Result<Admission<K>> {
        if start.deadline_ms <= now_ms {
            return Err(Error::Expired);
        }
        if self.0.runs.contains_key(&start.id) {
            return Err(Error::Conflict);
        }
        if start.exclusive.is_some()
            && let Some((id, _)) = self.0.runs.iter().find(|(_, r)| r.phase.active() && r.exclusive == start.exclusive)
        {
            return Ok(Admission::Existing(Job { id: *id, kind: PhantomData }));
        }
        self.0.runs.insert(
            start.id,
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
        Ok(Admission::Started(Job { id: start.id, kind: PhantomData }))
    }

    pub fn lookup(&self, run: &Run) -> Result<Job<K>> {
        if run.kind != K::KIND || !self.0.runs.contains_key(&run.id) {
            return Err(Error::Unavailable);
        }
        Ok(Job { id: run.id, kind: PhantomData })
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
        r.transition(Phase::Running(progress), now_ms)
    }

    pub fn finish(&mut self, job: Job<K>, outcome: K::Result, now_ms: u64) -> Result<()> {
        self.record(job)?.transition(Phase::Finished(outcome), now_ms)
    }

    /// The executor stops overdue work. A lost result makes no claim about external effects.
    pub fn recover(&mut self, now_ms: u64) -> Result<Vec<Job<K>>> {
        let mut resume = Vec::new();
        for (id, r) in &mut self.0.runs {
            if !r.phase.active() {
                continue;
            }
            if r.recovery == Recovery::MarkLost || now_ms >= r.deadline_ms {
                r.transition(Phase::Lost, now_ms)?;
            } else {
                resume.push(Job { id: *id, kind: PhantomData });
            }
        }
        Ok(resume)
    }

    pub fn retain_for_receipt(&mut self, job: Job<K>, until_ms: u64) -> Result<()> {
        let r = self.record(job)?;
        r.retain_until_ms = r.retain_until_ms.max(until_ms);
        Ok(())
    }

    pub fn expire(&mut self, now_ms: u64) {
        self.0.runs.retain(|_, r| r.phase.active() || r.retain_until_ms > now_ms);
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

    pub fn cancel(&mut self, job: Job<K>, access: Access, now_ms: u64) -> Result<Cancellation> {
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
        r.transition(Phase::Cancelling, now_ms)?;
        Ok(Cancellation::Requested)
    }

    /// Confirm only after the executor has reconciled effects and completed cleanup.
    pub fn cancelled(&mut self, job: Job<K>, now_ms: u64) -> Result<()> {
        let r = self.record(job)?;
        if !matches!(r.phase, Phase::Cancelling) {
            return Err(Error::Conflict);
        }
        r.transition(Phase::Cancelled, now_ms)
    }
}
