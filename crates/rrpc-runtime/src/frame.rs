use std::time::Duration;

use minicbor::{Decode, Decoder, Encode};
use rrpc_core::{Error, Request, Result, Task, decode, encode};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::Compression;

pub trait Transport: Send + Sync + 'static {
    fn peer(&self) -> Vec<u8>;
    /// Absent for unversioned transports, such as an in-memory test link.
    fn protocol(&self) -> Option<&[u8]> {
        None
    }
    fn open(&self) -> Task<'_, Pipe>;
}

/// Each exchange or ordered burst owns a byte stream. Dropping its writer ends the remote wait.
pub struct Pipe {
    pub(crate) send: Option<Box<dyn AsyncWrite + Unpin + Send>>,
    pub(crate) recv: Box<dyn AsyncRead + Unpin + Send>,
    send_as: Compression,
    receive_as: Compression,
}

impl Pipe {
    pub fn new(send: impl AsyncWrite + Unpin + Send + 'static, recv: impl AsyncRead + Unpin + Send + 'static) -> Self {
        Self {
            send: Some(Box::new(send)),
            recv: Box::new(recv),
            send_as: Compression::Plain,
            receive_as: Compression::Plain,
        }
    }

    /// Enable only the framing agreed by both peers for this connection.
    #[must_use]
    pub fn with_compression(self, compression: Compression) -> Self {
        self.framing(compression, compression)
    }

    pub(crate) fn framing(mut self, send: Compression, receive: Compression) -> Self {
        self.send_as = send;
        self.receive_as = receive;
        self
    }

    pub(crate) fn writer(&mut self) -> Result<Self> {
        Ok(Self::new(self.send.take().ok_or(Error::Disconnected)?, tokio::io::empty())
            .framing(self.send_as, self.receive_as))
    }

    pub(crate) async fn write(&mut self, value: impl Encode<()>, limit: usize) -> Result<()> {
        let (length, data) = self.send_as.pack(bounded(value, limit)?).await?;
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
        decode(&self.body(len, limit).await?)
    }

    pub(crate) async fn next<T: for<'a> Decode<'a, ()>>(
        &mut self,
        limits: crate::Limits,
    ) -> Result<(tokio::time::Instant, T)> {
        self.next_with(limits, |bytes| decode(bytes)).await
    }

    pub(crate) async fn ordered_reply(&mut self, limits: crate::Limits, first: bool) -> Result<OrderedReply> {
        let (_, reply) = self
            .next_with(limits, |bytes| {
                match decode(bytes) {
                    Ok((ticket, frame)) => Ok(OrderedReply::Numbered(ticket, frame)),
                    // Before reading a request the server can refuse the stream without a ticket.
                    // Only the exact initial failure proves that no handler ran.
                    Err(_) if first && bytes == encode(Frame::Failed(Error::Overloaded))? => Ok(OrderedReply::Refused),
                    Err(error) => Err(error),
                }
            })
            .await?;
        Ok(reply)
    }

    async fn next_with<T>(
        &mut self,
        limits: crate::Limits,
        parse: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<(tokio::time::Instant, T)> {
        let mut bytes = [0; 4];
        bytes[0] = self.recv.read_u8().await.map_err(|_| Error::Disconnected)?;
        let received = tokio::time::Instant::now();
        crate::limits::within(received + limits.io_timeout, async {
            self.recv.read_exact(&mut bytes[1..]).await.map_err(|_| Error::Disconnected)?;
            let data = self.body(u32::from_be_bytes(bytes), limits.frame_bytes).await?;
            Ok((received, parse(&data)?))
        })
        .await
    }

    pub(crate) async fn watch(&mut self, limits: crate::Limits) -> Result<Frame> {
        self.next(limits).await.map(|(_, frame)| frame)
    }

    async fn body(&mut self, header: u32, limit: usize) -> Result<Vec<u8>> {
        let (compression, len) = self.receive_as.body(header);
        if len > limit {
            return Err(Error::TooLarge);
        }
        let mut data = vec![0; len];
        self.recv.read_exact(&mut data).await.map_err(|_| Error::Disconnected)?;
        if compression == Compression::Zstd {
            data = crate::compression::unpack(data, limit).await?;
        }
        Ok(data)
    }
}

pub(crate) enum OrderedReply {
    Numbered(u64, Frame),
    Refused,
}

#[derive(Encode, Decode, minicbor::CborLen)]
#[cbor(map)]
pub(crate) struct Start {
    #[n(1)]
    pub direction: String,
    #[n(2)]
    pub name: String,
    #[n(3)]
    #[cbor(with = "minicbor::bytes")]
    pub input: Vec<u8>,
    #[n(5)]
    pub minimum: Option<u64>,
    #[n(6)]
    pub watching: bool,
    #[n(7)]
    pub remaining: Duration,
    #[n(8)]
    pub incremental: bool,
}

impl Start {
    pub(crate) fn ordered(request: &Request, limit: usize) -> Result<Self> {
        // As the budget shrinks the nanosecond component can grow. Reserve the largest
        // ticket and fraction now so a local size error never interrupts a previous write.
        let secs = request.method.timeout.ok_or(Error::Unsupported)?.as_secs();
        let start = Self::new(request, Duration::new(secs, 999_999_999));
        let len = minicbor::len((u64::MAX, &start));
        if len > limit || u32::try_from(len).is_err() {
            return Err(Error::TooLarge);
        }
        Ok(start)
    }

    pub(crate) fn new(r: &Request, remaining: Duration) -> Self {
        Self {
            direction: r.spec.direction.to_owned(),
            name: r.method.name.to_owned(),
            input: r.input.clone(),
            minimum: r.minimum,
            watching: r.watching,
            incremental: r.processing.is_some(),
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
    #[n(8)]
    Registered,
}

pub(crate) fn bounded(value: impl Encode<()>, limit: usize) -> Result<Vec<u8>> {
    let data = encode(value)?;
    if data.len() > limit || u32::try_from(data.len()).is_err() {
        return Err(Error::TooLarge);
    }
    Ok(data)
}

// Start is a CBOR map. The ordered pair is an array so a peer unaware of
// pipelining cannot mistake the first command for a standalone exchange.
pub(crate) enum First {
    Single(Start),
    Ordered(Start),
}

impl<'b> Decode<'b, ()> for First {
    fn decode(d: &mut Decoder<'b>, cx: &mut ()) -> std::result::Result<Self, minicbor::decode::Error> {
        if d.datatype()? == minicbor::data::Type::Array {
            let (ticket, request) = <(u64, Start)>::decode(d, cx)?;
            if ticket != 0 {
                return Err(minicbor::decode::Error::message("missing first request"));
            }
            Ok(Self::Ordered(request))
        } else {
            Start::decode(d, cx).map(Self::Single)
        }
    }
}

#[tokio::test]
async fn rrpc_two_keeps_the_length_and_cbor_of_a_call_and_reply() {
    async fn bytes(value: impl Encode<()>) -> Vec<u8> {
        let (send, mut recv) = tokio::io::duplex(132);
        Pipe::new(send, tokio::io::empty()).write(value, 128).await.unwrap();
        let mut bytes = vec![];
        recv.read_to_end(&mut bytes).await.unwrap();
        bytes
    }

    let call = Start {
        direction: "D".into(),
        name: "m".into(),
        input: vec![0],
        minimum: None,
        watching: false,
        remaining: Duration::from_secs(3),
        incremental: false,
    };
    assert_eq!(
        bytes(call).await,
        [0, 0, 0, 18, 0xa6, 1, 0x61, b'D', 2, 0x61, b'm', 3, 0x41, 0, 6, 0xf4, 7, 0x82, 3, 0, 8, 0xf4]
    );
    assert_eq!(bytes(Frame::Reply(vec![7])).await, [0, 0, 0, 6, 0x82, 2, 0xa1, 1, 0x41, 7]);
}
