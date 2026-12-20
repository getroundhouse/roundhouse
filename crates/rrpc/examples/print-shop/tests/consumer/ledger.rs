use rrpc_jobs::{Access, Cancellation, Job, Ledger, Phase, Recovery, Start};

use super::jobs::Print;

// One saved value keeps the executor's private spool reference with the public job state.
#[rrpc::message]
struct Checkpoint {
    #[n(1)]
    ledger: Vec<u8>,
    #[n(2)]
    spool: (Job<Print>, String),
}

fn start(id: u8) -> Start<Print> {
    Start { job: Job::from_id([id; 16]), exclusive: Some(vec![1]), deadline_ms: 100, recovery: Recovery::Resume }
}

#[test]
fn the_saved_ledger_survives_restart_and_only_cleanup_confirms_cancellation() {
    let mut jobs = Ledger::<Print>::default();
    let rrpc_jobs::Admission::Started(job) = jobs.admit(start(1), 0).unwrap() else { panic!() };
    assert!(
        matches!(jobs.admit(start(2),0).unwrap(),rrpc_jobs::Admission::Existing(existing) if existing.run()==job.run())
    );
    jobs.progress(job, 50, 1).unwrap();
    jobs.stoppable(job, true).unwrap();
    assert!(!jobs.status(job, Access::Observer).unwrap().cancellable);
    let status = jobs.status(job, Access::Controller).unwrap();
    assert!(status.cancellable);
    assert!(matches!(status.phase, Phase::Running(50)));
    jobs.stoppable(job, false).unwrap();
    assert_eq!(jobs.cancel(job, Access::Controller).unwrap(), Cancellation::CannotCancel);
    jobs.stoppable(job, true).unwrap();
    assert_eq!(jobs.cancel(job, Access::Observer).unwrap(), Cancellation::CannotCancel);
    assert_eq!(jobs.cancel(job, Access::Controller).unwrap(), Cancellation::Requested);

    let checkpoint = Checkpoint { ledger: jobs.save().unwrap(), spool: (job, "cover.pdf".into()) };
    let saved = rrpc::encode(checkpoint).unwrap();
    drop(jobs);

    let checkpoint: Checkpoint = rrpc::decode(&saved).unwrap();
    let mut jobs = Ledger::<Print>::load(&checkpoint.ledger).unwrap();
    let resumed = jobs.recover(99).unwrap()[0];
    assert_eq!(resumed.run(), job.run());
    assert_eq!(jobs.deadline_ms(resumed).unwrap(), 100);
    assert!(matches!(jobs.status(job, Access::Controller).unwrap().phase, Phase::Cancelling));
    let (owner, file) = checkpoint.spool;
    assert_eq!(owner.run(), resumed.run());
    assert_eq!(file, "cover.pdf");
    jobs.cancelled(resumed, 99).unwrap();
    let rrpc_jobs::Admission::Started(next) = jobs.admit(start(2), 99).unwrap() else { panic!() };
    assert!(jobs.recover(101).unwrap().is_empty());
    assert!(matches!(jobs.status(next, Access::Observer).unwrap().phase, Phase::Lost));

    // Each expired handle tells the desk which private spool reference it can release.
    assert!(jobs.expire(900_098).is_empty());
    assert!(matches!(jobs.expire(900_099).as_slice(), [expired] if expired.run() == job.run()));
    assert!(matches!(jobs.expire(900_101).as_slice(), [expired] if expired.run() == next.run()));
}
