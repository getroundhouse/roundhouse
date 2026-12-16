use std::path::{Path, PathBuf};

use rrpc_transfer_store::{Checkpoint, Digest, Failure, Identity, Local, Store};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

#[rrpc::message]
struct Record {
    #[n(1)]
    object: Identity,
    #[n(2)]
    deadline_ms: u64,
    #[n(3)]
    through: u64,
    #[n(4)]
    verified: Option<Digest>,
}

pub(super) struct Disk(pub(super) PathBuf);

pub(super) struct FileCopy {
    root: PathBuf,
    record: Record,
    data: File,
}

impl FileCopy {
    pub(super) async fn new(root: &Path, object: Identity, deadline_ms: u64) -> Self {
        let data = File::create_new(root.join("data")).await.unwrap();
        Self { root: root.to_owned(), data, record: Record { object, deadline_ms, through: 0, verified: None } }
    }

    async fn persist(&self) {
        let mut temp = File::create(self.root.join("write")).await.unwrap();
        temp.write_all(&rrpc::encode(&self.record).unwrap()).await.unwrap();
        temp.sync_all().await.unwrap();
        drop(temp);
        fs::rename(self.root.join("write"), self.root.join("checkpoint")).await.unwrap();
    }

    pub(super) async fn resume(root: &Path) -> Self {
        let record = Record::load(root).await;
        let mut data = File::options().read(true).write(true).open(root.join("data")).await.unwrap();
        data.set_len(record.through).await.unwrap();
        data.seek(std::io::SeekFrom::Start(record.through)).await.unwrap();
        Self { root: root.to_owned(), record, data }
    }
}

impl Record {
    async fn load(root: &Path) -> Self {
        rrpc::decode(&fs::read(root.join("checkpoint")).await.unwrap()).unwrap()
    }
}

async fn read(file: &mut File, start: u64, length: u32) -> Result<Vec<u8>, Failure> {
    file.seek(std::io::SeekFrom::Start(start)).await.unwrap();
    let mut data = vec![0; length as usize];
    file.read_exact(&mut data).await.map_err(|_| Failure::StorageUnavailable)?;
    Ok(data)
}

impl Local for FileCopy {
    fn length(&self) -> u64 {
        self.record.through
    }

    async fn read(&mut self, start: u64, length: u32) -> Result<Vec<u8>, Failure> {
        read(&mut self.data, start, length).await
    }
}

impl Checkpoint for FileCopy {
    fn identity(&self) -> &Identity {
        &self.record.object
    }

    fn deadline_ms(&self) -> u64 {
        self.record.deadline_ms
    }

    async fn append(&mut self, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        assert_eq!(start, self.record.through);
        self.data.seek(std::io::SeekFrom::Start(start)).await.unwrap();
        self.data.write_all(bytes).await.unwrap();
        self.data.sync_all().await.unwrap();
        self.record.through += bytes.len() as u64;
        self.persist().await;
        Ok(())
    }

    async fn publish(&mut self, checksum: Digest) -> Result<Vec<u8>, Failure> {
        self.record.verified = Some(checksum);
        self.persist().await;
        Ok(b"final".to_vec())
    }
}

pub(super) struct Frozen {
    file: File,
    length: u64,
}

impl Local for Frozen {
    fn length(&self) -> u64 {
        self.length
    }

    async fn read(&mut self, start: u64, length: u32) -> Result<Vec<u8>, Failure> {
        read(&mut self.file, start, length).await
    }
}

impl Store for Disk {
    type Reader = Frozen;

    async fn open(&self, key: &[u8]) -> Result<(String, u64, Digest, Frozen), Failure> {
        if key != b"final" {
            return Err(Failure::StorageUnavailable);
        }
        let record = Record::load(&self.0).await;
        let checksum = record.verified.ok_or(Failure::StorageUnavailable)?;
        // Take one private snapshot before verification. Even an in-place edit
        // to the catalog file cannot change a chunk on this upload or its retry.
        let mut original = File::open(self.0.join("data")).await.unwrap();
        let temp = tokio::task::spawn_blocking(tempfile::tempfile).await.unwrap().unwrap();
        let mut file = File::from_std(temp);
        let length = tokio::io::copy(&mut original, &mut file).await.unwrap();
        Ok((record.object.kind, record.object.size, checksum, Frozen { file, length }))
    }
}
