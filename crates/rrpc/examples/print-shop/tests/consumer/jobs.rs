//! The order names what to print. The job names one execution of that order.

use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use rrpc::{Admission, Context, Error, EventFeed, Feed, HandlerResult, Result};
use rrpc_jobs::{
    Access, Cancellable, Cancellation, HasOutput, Job, JobKind, Jobs, JobsClient, JobsService, Ledger, Phase, Recovery,
    Refusal, Report, Run, Start,
};
use rrpc_runtime::{Limits, Publishers, Session};
use rrpc_transfer_store::{Identity, Transfer};
use tokio::sync::watch;

use super::orders::OrderId;
use super::print::{Files, Paper, files};
use super::transport::local;

pub(super) enum Print {}
impl JobKind for Print {
    type Progress = u8;
    type Result = Transfer<Paper>;

    const KIND: &'static str = "print";
}
impl HasOutput for Print {}
impl Cancellable for Print {}

#[rrpc::message]
enum Submission {
    #[n(1)]
    Started(#[n(1)] Job<Print>),
    #[n(2)]
    Existing(#[n(1)] Job<Print>),
    #[n(3)]
    IdInUse,
}

// Admission is a local ledger operation. Printing has a separate execution deadline.
const ADMIT: Duration = Duration::from_secs(3);
const PRINT_MS: u64 = 300_000;

#[rrpc::service]
trait Printing {
    #[rpc(timeout = ADMIT)]
    fn start(order: OrderId, job: Job<Print>) -> Command<Submission>;
}

#[rrpc::protocol(subscription_open_timeout = ADMIT, subscription_read_timeout = Duration::from_secs(5))]
trait ToDesk: Printing + rrpc_jobs::Jobs + rrpc_transfers::Transfers {}

#[rrpc::protocol(subscription_open_timeout = ADMIT, subscription_read_timeout = Duration::from_secs(5))]
trait Monitor: rrpc_jobs::Jobs {}

#[derive(Clone)]
pub(super) struct Desk {
    state: Arc<Mutex<Printer>>,
    pub(super) files: Arc<Mutex<Files>>,
    access: Access,
}

struct Printer {
    jobs: Ledger<Print>,
    output: Publishers,
    changes: watch::Sender<()>,
    now_ms: u64,
}

impl Printing for Desk {
    fn start(&self, cx: Context, order: OrderId, job: Job<Print>) -> impl Future<Output = HandlerResult<Submission>> {
        ready(self.admit(order, job).and_then(|outcome| cx.reply(outcome)))
    }
}

impl Desk {
    fn admit(&self, order: OrderId, job: Job<Print>) -> Result<Submission> {
        if self.access != Access::Controller {
            return Err(Error::Unauthorized);
        }
        let mut printer = self.state.lock();
        let now = printer.now_ms;
        let request =
            Start { job, exclusive: Some(order.0.to_vec()), deadline_ms: now + PRINT_MS, recovery: Recovery::MarkLost };
        match printer.jobs.admit(request, now) {
            Ok(rrpc_jobs::Admission::Started(run)) => {
                printer.jobs.stoppable(run, true)?;
                Ok(Submission::Started(run))
            }
            Ok(rrpc_jobs::Admission::Existing(run)) => Ok(Submission::Existing(run)),
            Err(Error::Conflict) => Ok(Submission::IdInUse),
            Err(error) => Err(error),
        }
    }
}

type StatusFeed = Admission<Feed<Report, Report>, Refusal>;
type OutputFeed = Admission<EventFeed<Vec<u8>, u64>, Refusal>;

impl Jobs for Desk {
    fn status(&self, _: Context, run: Run) -> impl Future<Output = Result<StatusFeed>> {
        ready(self.status_feed(&run))
    }

    fn output(&self, cx: Context, run: Run) -> impl Future<Output = Result<OutputFeed>> {
        ready(self.output_feed(&cx, run))
    }

    fn cancel(&self, cx: Context, run: Run) -> impl Future<Output = HandlerResult<Cancellation>> {
        let mut printer = self.state.lock();
        let Ok(job) = printer.jobs.lookup(&run) else {
            return ready(cx.reply(Cancellation::UnknownOrExpired));
        };
        let outcome = printer.jobs.cancel(job, self.access);
        if outcome == Ok(Cancellation::Requested) {
            printer.changes.send_replace(());
        }
        ready(outcome.and_then(|answer| cx.reply(answer)))
    }
}

impl Desk {
    fn status_feed(&self, run: &Run) -> Result<StatusFeed> {
        let printer = self.state.lock();
        let Ok(job) = printer.jobs.lookup(run) else {
            return Ok(Admission::Refused(Refusal::UnknownOrExpired));
        };
        let changes = printer.changes.subscribe();
        let revision = printer.jobs.status(job, self.access)?.revision;
        let report = printer.jobs.report(run, self.access)?;
        let reports = Reports { desk: self.clone(), job, changes };
        Ok(Admission::Accepted(Feed::new(report, revision).follow(reports)))
    }

    fn output_feed(&self, cx: &Context, run: Run) -> Result<OutputFeed> {
        let printer = self.state.lock();
        let Ok(job) = printer.jobs.lookup(&run) else {
            return Ok(Admission::Refused(Refusal::UnknownOrExpired));
        };
        if self.access != Access::Controller || !printer.jobs.status(job, self.access)?.phase.active() {
            return Ok(Admission::Refused(Refusal::Denied));
        }
        Ok(Admission::Accepted(printer.output.open(JobsService::output(run), cx)?))
    }
}

impl Printer {
    fn expire(&mut self, now_ms: u64) -> Result<()> {
        for job in self.jobs.expire(now_ms) {
            self.output.retire(JobsService::output(job.run()))?;
        }
        Ok(())
    }
}

impl Desk {
    fn connect(&self, access: Access) -> Session {
        let handler = Self { access, ..self.clone() };
        match access {
            Access::Controller => local(ToDesk::server(handler)),
            Access::Observer => local(Monitor::server(handler)),
        }
    }
}

fn print_desk() -> (Desk, Identity) {
    let (files, target) = files();
    let printer = Printer {
        jobs: Ledger::default(),
        output: Publishers::new(1024, Limits::default()),
        changes: watch::channel(()).0,
        now_ms: 0,
    };
    (Desk { state: Arc::new(Mutex::new(printer)), files, access: Access::Controller }, target)
}

#[tokio::test]
async fn joining_returns_the_active_run_and_only_a_controller_can_request_cancellation() {
    fn new_job() -> Job<Print> {
        Job::from_id(*uuid::Uuid::new_v4().as_bytes())
    }

    let (desk, _) = print_desk();
    let controller = desk.connect(Access::Controller);
    let printing = PrintingClient::new(controller.client());

    let order = OrderId::new();
    let proposed = new_job();
    let Submission::Started(first) = printing.start(order, proposed).await.unwrap() else { panic!() };
    assert_eq!(first.run(), proposed.run());
    assert!(matches!(printing.start(order, proposed).await, Ok(Submission::IdInUse)));

    let second = new_job();
    let Submission::Existing(active) = printing.start(order, second).await.unwrap() else { panic!() };
    assert_eq!(active.run(), first.run());
    let jobs = JobsClient::new(controller.client());
    assert!(matches!(second.status(&jobs).snapshot().await.unwrap(), Admission::Refused(Refusal::UnknownOrExpired)));

    let monitor = desk.connect(Access::Observer);
    let observer = JobsClient::new(monitor.client());
    let Admission::Accepted(view) = active.status(&observer).snapshot().await.unwrap() else { panic!() };
    assert!(!view.cancellable);
    assert!(matches!(active.output(&observer).watch().await.unwrap(), Admission::Refused(Refusal::Denied)));
    assert_eq!(active.cancel(&observer).await.unwrap(), Cancellation::CannotCancel);
    let Admission::Accepted(mut status) = active.status(&jobs).watch().await.unwrap() else { panic!() };
    assert!(status.initial.cancellable);
    assert_eq!(active.cancel(&jobs).await.unwrap(), Cancellation::Requested);
    assert!(matches!(status.next().await.unwrap().phase, Phase::Cancelling));
    {
        // Only the executor can confirm that cleanup is complete.
        let mut printer = desk.state.lock();
        printer.jobs.cancelled(active, 1).unwrap();
        printer.changes.send_replace(());
    }
    assert!(matches!(status.next().await.unwrap().phase, Phase::Cancelled));
    desk.state.lock().now_ms = 2;
    let Submission::Started(fresh) = printing.start(order, new_job()).await.unwrap() else { panic!() };
    assert_ne!(fresh.run(), active.run());
    assert_eq!(active.cancel(&jobs).await.unwrap(), Cancellation::AlreadyFinished);
}

pub(super) async fn printer(finished: bool) -> (Desk, Session, Job<Print>, Identity) {
    let (desk, target) = print_desk();
    let controller = desk.connect(Access::Controller);
    let start =
        PrintingClient::new(controller.client()).start(OrderId::new(), Job::from_id(*uuid::Uuid::new_v4().as_bytes()));
    let Submission::Started(job) = start.await.unwrap() else { panic!() };
    if finished {
        let result = desk.files.lock().source.as_ref().unwrap().reference();
        desk.state.lock().jobs.finish(job, result, 3).unwrap();
    }
    (desk, controller, job, target)
}

#[tokio::test]
async fn expiring_a_job_retires_its_output_even_with_an_open_watch() {
    let (desk, controller, job, _) = printer(false).await;
    let jobs = JobsClient::new(controller.client());
    let topic = || JobsService::output(job.run());
    let Admission::Accepted(mut old) = job.output(&jobs).watch().await.unwrap() else { panic!() };
    let cursor = {
        let mut owner = desk.state.lock();
        let cursor = owner.output.publish(topic(), b"old".to_vec()).unwrap();
        let result = desk.files.lock().source.as_ref().unwrap().reference();
        owner.jobs.finish(job, result, 3).unwrap();
        owner.expire(900_002).unwrap();
        cursor
    };
    assert_eq!(old.next().await.unwrap().cursor(), cursor);
    desk.state.lock().expire(900_003).unwrap();
    assert!(matches!(job.output(&jobs).snapshot().await.unwrap(), Admission::Refused(Refusal::UnknownOrExpired)));
    let fresh = {
        let mut owner = desk.state.lock();
        let again = Start { job, exclusive: None, deadline_ms: 1_000_000, recovery: Recovery::MarkLost };
        assert!(matches!(owner.jobs.admit(again, 900_004), Ok(rrpc_jobs::Admission::Started(_))));
        owner.output.publish(topic(), b"new".to_vec()).unwrap()
    };
    assert_ne!(cursor.source.generation, fresh.source.generation);
    assert_eq!(fresh.through, 1);
    assert!(matches!(
        waiting::task::for_signal("old watch to report lost generation", old.next()).await,
        Err(Error::GenerationLost)
    ));
    assert!(matches!(job.output(&jobs).after(cursor).snapshot().await, Err(Error::GenerationLost)));
    let Admission::Accepted(history) = job.output(&jobs).snapshot().await.unwrap() else { panic!() };
    assert_eq!(history.events.len(), 1);
    assert_eq!(history.events[0].value, b"new");
}

#[tokio::test]
async fn a_job_found_in_a_summary_can_follow_progress_and_output_independently() {
    let (desk, controller, job, _target) = printer(false).await;
    let jobs = JobsClient::new(controller.client());
    let handle: Job<Print> = rrpc::decode(&rrpc::encode(job).unwrap()).unwrap();
    let Admission::Accepted(mut status) = handle.status(&jobs).watch().await.unwrap() else { panic!() };
    assert!(matches!(status.initial.phase, Phase::Accepted));
    let Admission::Accepted(mut output) = handle.output(&jobs).watch().await.unwrap() else { panic!() };
    {
        let mut owner = desk.state.lock();
        owner.jobs.progress(job, 50, 2).unwrap();
        owner.changes.send_replace(());
        owner.output.publish(JobsService::output(job.run()), b"halfway".to_vec()).unwrap();
    }
    assert!(matches!(status.next().await.unwrap().phase, Phase::Running(50)));
    assert_eq!(output.next().await.unwrap().value, b"halfway");
    drop(output);
    {
        let mut owner = desk.state.lock();
        let result = desk.files.lock().source.as_ref().unwrap().reference();
        owner.jobs.finish(job, result, 3).unwrap();
        owner.changes.send_replace(());
    }
    assert!(matches!(status.next().await.unwrap().phase, Phase::Finished(_)));
    assert!(desk.files.lock().ranges.is_empty());
}

struct Reports {
    desk: Desk,
    job: Job<Print>,
    changes: watch::Receiver<()>,
}

impl rrpc::FeedSource<Report> for Reports {
    async fn next(&mut self) -> Result<rrpc::Change<Report>> {
        self.changes.changed().await.map_err(|_| Error::Disconnected)?;
        let printer = self.desk.state.lock();
        Ok(rrpc::Change::Value {
            value: printer.jobs.report(&self.job.run(), self.desk.access)?,
            through: printer.jobs.status(self.job, self.desk.access)?.revision,
        })
    }
}
