use std::future::ready;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rrpc::{Admission, Client, Context, HandlerResult};
use rrpc_jobs::{Cancellation, Job, JobsClient, Phase, Refusal};
use rrpc_transfer_store::{
    Blob, Digest, Download, DownloadExt, Failure, Identity, Part, Range, RangeRead, Receipt, Receiver, Snapshot,
    Stored, Transfer, Transfers, TransfersClient, Upload, Verification, digest, upload,
};

use super::disk::{Disk, FileCopy};
use super::jobs::{Desk, Print, printer};

pub(super) enum Paper {}
impl Blob for Paper {
    const DEFERRED_DIGEST: bool = true;
    const KIND: &'static str = "paper";
}

pub(super) struct Files {
    pub(super) source: Option<Snapshot<Paper>>,
    pub(super) ranges: Vec<u64>,
    uploads: Receiver,
    offsets: Vec<u64>,
    interrupt: Option<tokio::sync::oneshot::Sender<Vec<u8>>>,
}

pub(super) fn files() -> (Arc<Mutex<Files>>, Identity) {
    let bytes = b"abcdefgh";
    let target = Identity {
        issuer: [9; 16],
        id: [10; 16],
        kind: Paper::KIND.to_string(),
        size: 8,
        verification: Verification::Known(digest(bytes)),
    };
    let source = Snapshot::new([1; 16], [2; 16], Arc::from(&bytes[..]), Verification::OnDownload).unwrap();
    let uploads = Receiver::new(target.clone(), 64).unwrap();
    let files = Files { source: Some(source), ranges: vec![], uploads, offsets: vec![], interrupt: None };
    (Arc::new(Mutex::new(files)), target)
}

impl Transfers for Desk {
    fn read_range(&self, cx: Context, range: Range) -> impl Future<Output = HandlerResult<Part>> {
        let mut desk = self.files.lock();
        desk.ranges.push(range.start);
        ready(cx.reply(desk.source.as_ref().map_or(Part::Failed(Failure::Expired), |source| source.read(range))))
    }

    fn checksum(
        &self,
        cx: Context,
        object: Identity,
    ) -> impl Future<Output = HandlerResult<std::result::Result<Digest, Failure>>> {
        let desk = self.files.lock();
        ready(cx.reply(desk.source.as_ref().ok_or(Failure::Expired).and_then(|s| s.checksum(&object))))
    }

    async fn stage(&self, cx: Context, request: Upload) -> HandlerResult<Receipt> {
        {
            let mut desk = self.files.lock();
            let start = request.chunk.start;
            desk.offsets.push(start);
            let receipt = desk.uploads.stage(request);
            if start != 0
                && matches!(receipt, Receipt::Through(_))
                && let Some(signal) = desk.interrupt.take()
            {
                signal.send(rrpc::encode(&desk.uploads)?).unwrap();
            } else {
                return cx.reply(receipt);
            }
        }
        std::future::pending().await
    }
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
    let (desk, session, job, target) = printer(true).await;
    let client = session.client();
    let reference = observe(&client, job).await;
    let discovered: Job<Print> = rrpc::decode(&rrpc::encode(job).unwrap()).unwrap();
    let second = observe(&client, discovered).await;
    assert_eq!(reference.identity(), second.identity());
    assert!(desk.files.lock().ranges.is_empty());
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
    assert_eq!(desk.files.lock().ranges, [6, 0, 2, 4, 6]);
    let key = local.key().to_vec();
    drop((local, stage));
    desk.files.lock().source = None;

    let deadline = Instant::now() + waiting::LIMIT;
    let catalog = Disk(dir.path().to_owned());
    let mut source = Stored::<Paper>::reopen(&catalog, &key, deadline).await.unwrap();
    tokio::fs::write(dir.path().join("data"), b"abcdEFGH").await.unwrap();
    for _ in 0..2 {
        let new = upload(&client, &mut source, target.clone(), deadline).await.unwrap().unwrap();
        assert_eq!(new.identity(), &target);
    }
    assert_eq!(desk.files.lock().uploads.verified().unwrap(), b"abcdefgh");
    assert!(matches!(Stored::<Paper>::reopen(&catalog, &key, deadline).await, Err(Failure::IntegrityMismatch)));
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
    let (_desk, session, job, _target) = printer(true).await;
    let client = session.client();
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
async fn an_interrupted_upload_resumes_the_same_pinned_source_from_the_receivers_checkpoint() {
    use rrpc_transfer_store::{Checkpoint, MAX_CHUNK};

    let (desk, session, _job, mut target) = printer(true).await;
    let client = session.client();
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
    let deadline = Instant::now() + waiting::LIMIT;
    let catalog = Disk(dir.path().to_owned());
    let mut source = Stored::<Paper>::reopen(&catalog, &key, deadline).await.unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut owner = desk.files.lock();
        owner.uploads = Receiver::new(target.clone(), target.size).unwrap();
        owner.interrupt = Some(tx);
    }
    let checkpoint = tokio::select! {
        result = rx => result.unwrap(),
        _ = upload(&client,&mut source,target.clone(),deadline) => panic!("received an interrupted reply"),
    };
    desk.files.lock().uploads = rrpc::decode(&checkpoint).unwrap();
    let replacement = dir.path().join("replacement");
    tokio::fs::write(&replacement, vec![9; bytes.len()]).await.unwrap();
    tokio::fs::rename(replacement, dir.path().join("data")).await.unwrap();
    let receipt = upload(&client, &mut source, target.clone(), deadline).await.unwrap().unwrap();
    assert_eq!(receipt.identity(), &target);
    let owner = desk.files.lock();
    assert_eq!(owner.offsets, [0, u64::from(MAX_CHUNK), 0, 2 * u64::from(MAX_CHUNK)]);
    assert_eq!(owner.uploads.verified().unwrap(), bytes);
}
