use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rrpc::{Admission, Client, Context, Error, EventFeed, Feed, Reply, Result, Task};
use rrpc_jobs::{
    Access, Cancellable, Cancellation, HasOutput, Job, JobKind, Jobs, JobsClient, Ledger, Phase, Recovery, Refusal,
    Report, Run, Start,
};
use rrpc_runtime::{Limits, Pipe, Server, Session, Transport};
use rrpc_transfer_store::{
    Blob, Digest, Download, DownloadExt, Failure, Identity, Part, Range, RangeRead, Receipt, Receiver, Snapshot,
    Stored, Transfer, Transfers, TransfersClient, Upload, Verification, digest, upload,
};
use tokio::io::{duplex, split};
use tokio::sync::Mutex;

use super::disk::{Disk, FileCopy};

enum Paper {}
impl Blob for Paper {
    const DEFERRED_DIGEST: bool = true;
    const KIND: &'static str = "paper";
}
enum Print {}
impl JobKind for Print {
    type Progress = u8;
    type Result = Transfer<Paper>;

    const KIND: &'static str = "print";
}
impl HasOutput for Print {}
impl Cancellable for Print {}

#[rrpc::protocol(subscription_open_timeout=Duration::from_secs(3),subscription_read_timeout=Duration::from_secs(5))]
trait Press: rrpc_jobs::Jobs + rrpc_transfers::Transfers {}

struct Printer {
    jobs: Ledger<Print>,
    source: Option<Snapshot<Paper>>,
    ranges: Vec<u64>,
    uploads: Receiver,
    offsets: Vec<u64>,
    interrupt: Option<tokio::sync::oneshot::Sender<Vec<u8>>>,
    output: rrpc_runtime::Outbox<Vec<u8>>,
    changes: tokio::sync::watch::Sender<u64>,
    allowed: bool,
}

#[derive(Clone)]
struct Desk(Arc<Mutex<Printer>>);

impl Jobs for Desk {
    async fn status(&self, _: Context, run: Run) -> Result<Admission<Feed<Report, Report>, Refusal>> {
        let desk = self.0.lock().await;
        let job = desk.jobs.lookup(&run)?;
        let revision = desk.jobs.status(job, Access::Observer)?.revision;
        let changes = Arc::new(Mutex::new(desk.changes.subscribe()));
        let report = desk.jobs.report(&run, Access::Observer)?;
        let owner = self.0.clone();
        Ok(Admission::Accepted(Feed::new(report, revision).follow(move || {
            let changes = changes.clone();
            let owner = owner.clone();
            let run = run.clone();
            async move {
                changes.lock().await.changed().await.map_err(|_| Error::Disconnected)?;
                let desk = owner.lock().await;
                Ok(rrpc::Change::Value {
                    value: desk.jobs.report(&run, Access::Observer)?,
                    through: desk.jobs.status(job, Access::Observer)?.revision,
                })
            }
        })))
    }

    async fn output(&self, cx: Context, run: Run) -> Result<Admission<EventFeed<Vec<u8>, u64>, Refusal>> {
        let desk = self.0.lock().await;
        if !desk.allowed || desk.jobs.lookup(&run).is_err() {
            return Ok(Admission::Refused(Refusal::Denied));
        }
        Ok(Admission::Accepted(desk.output.open(&cx)?))
    }

    async fn cancel(&self, _: Context, run: Run) -> Result<Reply<Cancellation>> {
        let mut desk = self.0.lock().await;
        let job = desk.jobs.lookup(&run)?;
        desk.jobs.cancel(job, Access::Controller, 4).map(Reply::new)
    }
}

impl Transfers for Desk {
    async fn read_range(&self, _: Context, range: Range) -> Result<Reply<Part>> {
        let mut desk = self.0.lock().await;
        desk.ranges.push(range.start);
        Ok(Reply::new(desk.source.as_ref().map_or(Part::Failed(Failure::Expired), |source| source.read(range))))
    }

    async fn checksum(&self, _: Context, object: Identity) -> Result<Reply<std::result::Result<Digest, Failure>>> {
        let desk = self.0.lock().await;
        Ok(Reply::new(desk.source.as_ref().ok_or(Failure::Expired).and_then(|s| s.checksum(&object))))
    }

    async fn stage(&self, _: Context, request: Upload) -> Result<Reply<Receipt>> {
        let mut desk = self.0.lock().await;
        let start = request.chunk.start;
        desk.offsets.push(start);
        let receipt = desk.uploads.stage(request);
        if start != 0
            && matches!(receipt, Receipt::Through(_))
            && let Some(signal) = desk.interrupt.take()
        {
            signal.send(rrpc::encode(&desk.uploads)?).unwrap();
            drop(desk);
            return std::future::pending().await;
        }
        Ok(Reply::new(receipt))
    }
}

pub(super) struct Loopback(pub(super) Server);
impl Transport for Loopback {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let (a, b) = duplex(512);
            let (rx, tx) = split(a);
            let server = self.0.clone();
            tokio::spawn(async move {
                let _ = server.serve(Pipe::new(tx, rx)).await;
            });
            let (rx, tx) = split(b);
            Ok(Pipe::new(tx, rx))
        })
    }
}

fn start(id: u8) -> Start {
    Start { id: [id; 16], exclusive: Some(vec![1]), deadline_ms: 100, recovery: Recovery::Resume }
}

fn printer(finished: bool) -> (Desk, Client, Job<Print>, Identity) {
    let mut jobs = Ledger::<Print>::default();
    let rrpc_jobs::Admission::Started(job) = jobs.admit(start(1), 0).unwrap() else { panic!() };
    let bytes = b"abcdefgh";
    let target = Identity {
        issuer: [9; 16],
        id: [10; 16],
        kind: Paper::KIND.to_string(),
        size: 8,
        verification: Verification::Known(digest(bytes)),
    };
    let source = Snapshot::new([1; 16], [2; 16], Arc::from(&bytes[..]), Verification::OnDownload).unwrap();
    if finished {
        jobs.finish(job, source.reference(), 3).unwrap();
    }
    let jobs = Ledger::load(&jobs.save().unwrap()).unwrap();
    let uploads = Receiver::new(target.clone(), 64).unwrap();
    let desk = Desk(Arc::new(Mutex::new(Printer {
        jobs,
        source: Some(source),
        ranges: vec![],
        uploads,
        offsets: vec![],
        interrupt: None,
        output: rrpc_runtime::Outbox::new(
            [3; 16],
            rrpc_jobs::JobsService::output(),
            rrpc_runtime::Timeline::default(),
            1024,
            Limits::default(),
        )
        .unwrap(),
        changes: tokio::sync::watch::channel(1).0,
        allowed: !finished,
    })));
    let server = Loopback(Server::new(Press::server(desk.clone()), Limits::default()));
    (desk, Press::client(Session::new(server, Limits::default())), job, target)
}

async fn observe(client: &Client, job: Job<Print>) -> Transfer<Paper> {
    let jobs = JobsClient::new(client.clone());
    let Admission::Accepted(status) = job.status(&jobs).snapshot().await.unwrap() else { panic!() };
    let Phase::Finished(reference) = status.phase else { panic!() };
    reference
}

fn expiry() -> u64 {
    u64::try_from((SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + Duration::from_mins(1)).as_millis()).unwrap()
}

#[tokio::test]
async fn a_finished_job_yields_a_reference_and_verified_bytes_survive_the_sources_expiry() {
    let (desk, client, job, target) = printer(true);
    let reference = observe(&client, job).await;
    let discovered: Job<Print> = rrpc::decode(&rrpc::encode(job).unwrap()).unwrap();
    let second = observe(&client, discovered).await;
    assert_eq!(reference.identity(), second.identity());
    assert!(desk.0.lock().await.ranges.is_empty());
    assert_eq!(job.cancel(&JobsClient::new(client.clone())).await.unwrap(), Cancellation::AlreadyFinished);
    assert!(matches!(
        job.output(&JobsClient::new(client.clone())).watch().await.unwrap(),
        Admission::Refused(Refusal::Denied)
    ));

    let ranges = TransfersClient::new(client.clone());
    let part = reference.read_range(&ranges, 6, 4).await.unwrap();
    assert!(matches!(part,Part::Data(_,chunk) if chunk.bytes==b"gh"));
    let dir = tempfile::tempdir().unwrap();
    let mut stage = FileCopy::new(dir.path(), reference.identity().clone(), expiry()).await;
    for end in [2, 4, 6] {
        assert!(matches!(reference.download(&client,&mut stage,2).await.unwrap(),Download::Progress(n) if n==end));
    }
    drop(stage);
    let mut stage = FileCopy::resume(dir.path()).await;
    let mut wrong = reference.identity().clone();
    wrong.id = [8; 16];
    let other = Transfer::<Paper>::bind(wrong).unwrap();
    assert!(matches!(
        other.download(&client, &mut stage, 2).await.unwrap(),
        Download::Incomplete(Failure::SourceUnavailable)
    ));
    assert_eq!(rrpc_transfer_store::Local::length(&stage), 6);
    let Download::Complete(local) = reference.download(&client, &mut stage, 2).await.unwrap() else { panic!() };
    assert_eq!(desk.0.lock().await.ranges, [6, 0, 2, 4, 6]);
    let key = local.key().to_vec();
    drop((local, stage));
    desk.0.lock().await.source = None;

    let deadline = Instant::now() + Duration::from_secs(5);
    let catalog = Disk(dir.path().to_owned());
    let mut source = Stored::<Paper>::reopen(&catalog, &key, deadline).await.unwrap();
    tokio::fs::write(dir.path().join("data"), b"abcdEFGH").await.unwrap();
    for _ in 0..2 {
        let new = upload(&client, &mut source, target.clone(), deadline).await.unwrap().unwrap();
        assert_eq!(new.identity(), &target);
    }
    assert_eq!(desk.0.lock().await.uploads.verified().unwrap(), b"abcdefgh");
    assert!(matches!(Stored::<Paper>::reopen(&catalog, &key, deadline).await, Err(Failure::IntegrityMismatch)));
}

#[test]
fn execution_state_survives_restart_and_only_cleanup_confirms_cancellation() {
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
    assert_eq!(jobs.cancel(job, Access::Controller, 1).unwrap(), Cancellation::CannotCancel);
    jobs.stoppable(job, true).unwrap();
    assert_eq!(jobs.cancel(job, Access::Observer, 1).unwrap(), Cancellation::CannotCancel);
    assert_eq!(jobs.cancel(job, Access::Controller, 1).unwrap(), Cancellation::Requested);

    let mut jobs = Ledger::<Print>::load(&jobs.save().unwrap()).unwrap();
    let resumed = jobs.recover(99).unwrap()[0];
    assert_eq!(resumed.run(), job.run());
    assert_eq!(jobs.deadline_ms(resumed).unwrap(), 100);
    assert!(matches!(jobs.status(job, Access::Controller).unwrap().phase, Phase::Cancelling));
    jobs.cancelled(job, 99).unwrap();
    let rrpc_jobs::Admission::Started(next) = jobs.admit(start(2), 99).unwrap() else { panic!() };
    assert!(jobs.recover(101).unwrap().is_empty());
    assert!(matches!(jobs.status(next, Access::Observer).unwrap().phase, Phase::Lost));
    let mut forged = job.run();
    forged.kind = "unrelated".to_owned();
    assert!(matches!(jobs.lookup(&forged), Err(Error::Unavailable)));
    jobs.retain_for_receipt(job, 1_000_000_000).unwrap();
    jobs.expire(900_000_000);
    assert!(jobs.lookup(&job.run()).is_ok());
    assert!(jobs.lookup(&next.run()).is_err());
}

struct Stalled {
    object: Identity,
    offset: u64,
    deadline: u64,
}

impl rrpc_transfer_store::Local for Stalled {
    fn length(&self) -> u64 {
        self.offset
    }

    fn read(&mut self, _: u64, _: u32) -> impl Future<Output = std::result::Result<Vec<u8>, Failure>> + Send {
        std::future::ready(Ok(b"abcdefgh".to_vec()))
    }
}

impl rrpc_transfer_store::Checkpoint for Stalled {
    fn identity(&self) -> &Identity {
        &self.object
    }

    fn deadline_ms(&self) -> u64 {
        self.deadline
    }

    fn append(&mut self, _: u64, _: &[u8]) -> impl Future<Output = std::result::Result<(), Failure>> + Send {
        std::future::pending()
    }

    fn publish(&mut self, _: Digest) -> impl Future<Output = std::result::Result<Vec<u8>, Failure>> + Send {
        std::future::pending()
    }
}

#[tokio::test(start_paused = true)]
async fn the_original_download_deadline_also_bounds_stuck_appends_and_publication() {
    let (_desk, client, job, _target) = printer(true);
    let reference = observe(&client, job).await;
    for offset in [0, 8] {
        let mut stalled = Stalled { object: reference.identity().clone(), offset, deadline: expiry() };
        assert!(matches!(
            reference.download(&client, &mut stalled, 8).await.unwrap(),
            Download::Incomplete(Failure::Expired)
        ));
    }
}

#[tokio::test]
async fn a_job_found_in_a_summary_can_follow_progress_and_output_independently() {
    let (desk, client, job, _target) = printer(false);
    let jobs = JobsClient::new(client);
    let handle: Job<Print> = rrpc::decode(&rrpc::encode(job).unwrap()).unwrap();
    let Admission::Accepted(mut status) = handle.status(&jobs).watch().await.unwrap() else { panic!() };
    assert!(matches!(status.initial.phase, Phase::Accepted));
    let Admission::Accepted(mut output) = handle.output(&jobs).watch().await.unwrap() else { panic!() };
    {
        let mut owner = desk.0.lock().await;
        owner.jobs.progress(job, 50, 2).unwrap();
        owner.changes.send_replace(2);
        owner.output.publish(b"halfway".to_vec()).unwrap();
    }
    assert!(matches!(status.next().await.unwrap().phase, Phase::Running(50)));
    assert_eq!(output.next().await.unwrap().value, b"halfway");
    drop(output);
    {
        let mut owner = desk.0.lock().await;
        let result = owner.source.as_ref().unwrap().reference();
        owner.jobs.finish(job, result, 3).unwrap();
        owner.changes.send_replace(3);
    }
    assert!(matches!(status.next().await.unwrap().phase, Phase::Finished(_)));
    assert!(desk.0.lock().await.ranges.is_empty());
}

#[tokio::test]
async fn a_lost_intermediate_reply_resumes_the_same_pinned_upload_from_the_receivers_checkpoint() {
    use rrpc_transfer_store::{Checkpoint, MAX_CHUNK};

    let (desk, client, _job, mut target) = printer(true);
    let chunk = MAX_CHUNK as usize;
    let mut bytes = vec![1; 2 * chunk + 5];
    bytes[chunk..2 * chunk].fill(2);
    bytes[2 * chunk..].fill(3);
    let checksum = digest(&bytes);
    target.size = bytes.len() as u64;
    target.verification = Verification::Known(checksum);
    let dir = tempfile::tempdir().unwrap();
    let mut file = FileCopy::new(dir.path(), target.clone(), expiry()).await;
    file.append(0, &bytes).await.unwrap();
    let key = file.publish(checksum).await.unwrap();
    drop(file);
    let deadline = Instant::now() + Duration::from_secs(30);
    let catalog = Disk(dir.path().to_owned());
    let mut source = Stored::<Paper>::reopen(&catalog, &key, deadline).await.unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut owner = desk.0.lock().await;
        owner.uploads = Receiver::new(target.clone(), target.size).unwrap();
        owner.interrupt = Some(tx);
    }
    let checkpoint = tokio::select! {
        result = rx => result.unwrap(),
        _ = upload(&client,&mut source,target.clone(),deadline) => panic!("received an interrupted reply"),
    };
    desk.0.lock().await.uploads = rrpc::decode(&checkpoint).unwrap();
    let replacement = dir.path().join("replacement");
    tokio::fs::write(&replacement, vec![9; bytes.len()]).await.unwrap();
    tokio::fs::rename(replacement, dir.path().join("data")).await.unwrap();
    let receipt = upload(&client, &mut source, target.clone(), deadline).await.unwrap().unwrap();
    assert_eq!(receipt.identity(), &target);
    let owner = desk.0.lock().await;
    assert_eq!(owner.offsets, [0, u64::from(MAX_CHUNK), 0, 2 * u64::from(MAX_CHUNK)]);
    assert_eq!(owner.uploads.verified().unwrap(), bytes);
}
