use std::time::Duration;

use minicbor::{Decode, Encode};
use rrpc_core::{Error, OperationId, Request, Result, Task, decode, encode};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub trait Transport: Send + Sync + 'static {
    fn peer(&self) -> Vec<u8>;
    fn open(&self) -> Task<'_, Pipe>;
}

/// Each exchange owns an ordered byte stream. Dropping its writer ends the remote wait.
pub struct Pipe {
    pub(crate) send: Option<Box<dyn AsyncWrite + Unpin + Send>>,
    pub(crate) recv: Box<dyn AsyncRead + Unpin + Send>,
}

impl Pipe {
    pub fn new(send: impl AsyncWrite + Unpin + Send + 'static, recv: impl AsyncRead + Unpin + Send + 'static) -> Self {
        Self { send: Some(Box::new(send)), recv: Box::new(recv) }
    }

    pub(crate) async fn write(&mut self, value: impl Encode<()>, limit: usize) -> Result<()> {
        let data = bounded(value, limit)?;
        let length = u32::try_from(data.len()).map_err(|_| Error::TooLarge)?;
        // Dropping a cancelled write closes this stream. Only a complete frame
        // returns the writer to the pipe for the next value or error.
        let mut send = self.send.take().ok_or(Error::Disconnected)?;
        send.write_u32(length).await.map_err(|_| Error::Disconnected)?;
        send.write_all(&data).await.map_err(|_| Error::Disconnected)?;
        send.flush().await.map_err(|_| Error::Disconnected)?;
        self.send = Some(send);
        Ok(())
    }

    pub(crate) async fn read<T: for<'a> Decode<'a, ()>>(&mut self, limit: usize) -> Result<T> {
        let len = self.recv.read_u32().await.map_err(|_| Error::Disconnected)?;
        self.body(len, limit).await
    }

    pub(crate) async fn watch(&mut self, limits: crate::Limits) -> Result<Frame> {
        let mut bytes = [0; 4];
        bytes[0] = self.recv.read_u8().await.map_err(|_| Error::Disconnected)?;
        crate::limits::within(tokio::time::Instant::now() + limits.io_timeout, async {
            self.recv.read_exact(&mut bytes[1..]).await.map_err(|_| Error::Disconnected)?;
            self.body(u32::from_be_bytes(bytes), limits.frame_bytes).await
        })
        .await
    }

    async fn body<T: for<'a> Decode<'a, ()>>(&mut self, len: u32, limit: usize) -> Result<T> {
        if len as usize > limit {
            return Err(Error::TooLarge);
        }
        let mut data = vec![0; len as usize];
        self.recv.read_exact(&mut data).await.map_err(|_| Error::Disconnected)?;
        decode(&data)
    }
}

#[derive(Encode, Decode)]
#[cbor(map)]
pub(crate) struct Start {
    #[n(1)]
    pub direction: String,
    #[n(2)]
    pub name: String,
    #[n(3)]
    #[cbor(with = "minicbor::bytes")]
    pub input: Vec<u8>,
    #[n(4)]
    pub id: Option<OperationId>,
    #[n(5)]
    pub minimum: Option<u64>,
    #[n(6)]
    pub watching: bool,
    #[n(7)]
    pub remaining: Duration,
    #[n(8)]
    pub incremental: Option<bool>,
}

impl Start {
    pub(crate) fn new(r: &Request, remaining: Duration) -> Self {
        Self {
            direction: r.spec.direction.to_owned(),
            name: r.method.name.to_owned(),
            input: r.input.clone(),
            id: r.id.clone(),
            minimum: r.minimum,
            watching: r.watching,
            incremental: r.processing.as_ref().map(|_| true),
            remaining,
        }
    }
}

#[derive(Encode, Decode)]
#[cbor(map)]
pub(crate) enum Frame {
    #[n(1)]
    Failed(#[n(1)] Error),
    #[n(2)]
    Reply(
        #[n(1)]
        #[cbor(with = "minicbor::bytes")]
        Vec<u8>,
    ),
    #[n(3)]
    Refused(
        #[n(1)]
        #[cbor(with = "minicbor::bytes")]
        Vec<u8>,
    ),
    #[n(4)]
    Accepted {
        #[n(1)]
        through: u64,
        #[n(2)]
        size: u64,
    },
    #[n(5)]
    Page(
        #[n(1)]
        #[cbor(with = "minicbor::bytes")]
        Vec<u8>,
    ),
    #[n(6)]
    Value(
        #[n(1)]
        #[cbor(with = "minicbor::bytes")]
        Vec<u8>,
        #[n(2)] u64,
    ),
    #[n(7)]
    Progress(#[n(1)] u64),
}

pub(crate) fn bounded(value: impl Encode<()>, limit: usize) -> Result<Vec<u8>> {
    let data = encode(value)?;
    if data.len() > limit || u32::try_from(data.len()).is_err() {
        return Err(Error::TooLarge);
    }
    Ok(data)
}
