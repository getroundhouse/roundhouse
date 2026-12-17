//! One request and one reply per bidirectional stream. Each sender finishes its half so the other end can reject a
//! partial message or a second request. The first stream, which admitted this peer, owns the accept loop.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use connection_iroh::{Connection, RecvStream, SendStream};
use protocol::client::{ApiError, ErrorCode};
use protocol::frame::{self, MAX_FRAME_BYTES};
use protocol::rpc::{Route, StreamReply};
use serde::de::DeserializeOwned;
use tokio::io::AsyncReadExt as _;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const WRITE_WITHIN: Duration = Duration::from_secs(30);
const READ_WITHIN: Duration = Duration::from_secs(60);
// Match the short registration budget. JSON transfers keep their own gap limit after classification.
const PREFIX_WITHIN: Duration = Duration::from_secs(3);
/// Includes tasks still reading and writing. Long operations (such as waiting for a device) may hold a slot.
const CONCURRENT: usize = 32;

async fn send(mut stream: SendStream, mut bytes: &[u8], route: Route) -> io::Result<()> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the message exceeds the frame limit"));
    }
    if route == Route::Transfer {
        stream.set_priority(-1).map_err(io::Error::other)?;
    }
    while !bytes.is_empty() {
        let written = tokio::time::timeout(WRITE_WITHIN, stream.write(bytes))
            .await
            .map_err(|e| io::Error::new(io::ErrorKind::TimedOut, e))??;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        bytes = &bytes[written..];
    }
    stream.finish().map_err(io::Error::other)
}

/// A large upload over a relay can take minutes. Limit the gap between reads. The caller sets its own deadline
/// for the operation, so it can wait as long as it needs for the first byte of a reply.
async fn receive(
    stream: impl tokio::io::AsyncRead + Unpin,
    first_within: Option<Duration>,
    mut first_byte: impl FnMut(),
) -> io::Result<Vec<u8>> {
    let mut reader = stream.take(MAX_FRAME_BYTES as u64 + 1);
    let mut within = first_within;
    let mut bytes = Vec::new();
    loop {
        let read = reader.read_buf(&mut bytes);
        let received = match within {
            Some(limit) => {
                tokio::time::timeout(limit, read).await.map_err(|e| io::Error::new(io::ErrorKind::TimedOut, e))??
            }
            None => read.await?,
        };
        if received == 0 {
            return Ok(bytes);
        }
        if bytes.len() == received {
            first_byte();
        }
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the message exceeds the frame limit"));
        }
        within = Some(READ_WITHIN);
    }
}

/// Limit transfers on the sending side as well, so they can't occupy all the receiver's handlers.
pub struct Calls {
    connection: Connection,
    transfers: Semaphore,
    waiting: AtomicUsize,
}

struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Calls {
    pub fn new(connection: Connection) -> Self {
        Self { connection, transfers: Semaphore::new(4), waiting: AtomicUsize::new(0) }
    }

    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    /// Never retry on the control stream. Losing the reply doesn't say whether the request took effect.
    pub async fn call(&self, request: &[u8], route: Route) -> io::Result<Vec<u8>> {
        self.call_observed(request, route, || {}, || {}).await
    }

    pub async fn call_observed(
        &self,
        request: &[u8],
        route: Route,
        sending: impl FnOnce(),
        first_byte: impl FnMut(),
    ) -> io::Result<Vec<u8>> {
        let _waiting = Waiting::new(&self.waiting);
        let _transfer = if route == Route::Transfer {
            Some(self.transfers.acquire().await.map_err(io::Error::other)?)
        } else {
            None
        };
        let (write, read) = self.connection.open_bi().await.map_err(io::Error::other)?;
        sending();
        send(write, request, route).await?;
        receive(read, None, first_byte).await
    }
}

/// Dropping this future stops accepting and discards incomplete requests. A request already read runs to completion
/// even if the caller goes away. The handler decides whether the link still allows the call before acting on it.
pub async fn serve<R, F, A>(connection: Connection, route: fn(&R) -> Route, answer: F)
where
    R: DeserializeOwned + Send + 'static,
    F: Fn(Result<R, serde_json::Error>, u64) -> A + Send + Sync + 'static,
    A: Future<Output = Result<StreamReply, ApiError>> + Send + 'static,
{
    serve_with(connection, route, answer, None, |_, _| std::future::ready(())).await;
}

// Goes at client protocol 8. Only 6 needs `serve_with` to distinguish Projects streams from JSON calls.
// A truncated discriminator shares one registration budget, even if the bytes arrive separately.
async fn discriminate(read: &mut (impl tokio::io::AsyncRead + Unpin), prefix: [u8; 4]) -> io::Result<Option<u8>> {
    tokio::time::timeout(PREFIX_WITHIN, async {
        let first = read.read_u8().await?;
        if first != prefix[0] {
            return Ok(Some(first));
        }
        let mut rest = [0; 3];
        read.read_exact(&mut rest).await?;
        if rest != prefix[1..] {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(None)
    })
    .await
    .map_err(|_| io::ErrorKind::TimedOut)?
}

/// The control stream has agreed to a second framing. One accept loop owns both kinds of
/// stream. The prefix cannot start a JSON object. Long-lived watches release their read slots.
pub async fn serve_with<R, F, A, S, B>(
    connection: Connection,
    route: fn(&R) -> Route,
    answer: F,
    prefix: Option<[u8; 4]>,
    serve_other: S,
) where
    R: DeserializeOwned + Send + 'static,
    F: Fn(Result<R, serde_json::Error>, u64) -> A + Send + Sync + 'static,
    A: Future<Output = Result<StreamReply, ApiError>> + Send + 'static,
    S: Fn(SendStream, RecvStream) -> B + Send + Sync + 'static,
    B: Future<Output = ()> + Send + 'static,
{
    let slots = Arc::new(Semaphore::new(CONCURRENT));
    let other = Arc::new(serve_other);
    let answer = Arc::new(answer);
    let mut reading = JoinSet::new();
    loop {
        let Ok(permit) = slots.clone().acquire_owned().await else { return };
        let Ok((write, mut read)) = connection.accept_bi().await else { return };
        while reading.try_join_next().is_some() {}
        let answer = answer.clone();
        let other = other.clone();
        reading.spawn(async move {
            let first = if let Some(prefix) = prefix {
                match discriminate(&mut read, prefix).await {
                    Ok(Some(byte)) => Some(byte),
                    Ok(None) => {
                        drop(permit);
                        other(write, read).await;
                        return;
                    }
                    Err(_) => return,
                }
            } else {
                None
            };
            let Ok(bytes) = receive(first.as_slice().chain(read), Some(READ_WITHIN), || {}).await else {
                return;
            };
            let Ok(request) = tokio::task::spawn_blocking(move || frame::decode::<R>(&bytes)).await else { return };
            let path = request.as_ref().map_or(Route::Call, route);
            // Only the handler needs to outlive the reader. Release its connection state before writing the reply.
            let handling = (path != Route::Ordered).then(|| answer(request, write.id().index()));
            tokio::spawn(async move {
                let reply = match handling {
                    Some(call) => call.await,
                    None => Err(ApiError::new(ErrorCode::InvalidRequest, "this request belongs on the control stream")),
                };
                let encoded = if path == Route::Transfer {
                    let Ok(encoded) = tokio::task::spawn_blocking(move || StreamReply::encode(reply)).await else {
                        return;
                    };
                    encoded
                } else {
                    StreamReply::encode(reply)
                };
                if let Ok(bytes) = encoded {
                    let _ = send(write, &bytes, path).await;
                }
                drop(permit);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncWriteExt as _, duplex};
    use tokio::time::Instant;

    use super::*;

    #[tokio::test(start_paused = true)]
    #[expect(
        clippy::disallowed_methods,
        reason = "on tokio's paused clock the first byte arrives halfway through the deadline"
    )]
    async fn a_split_discriminator_uses_one_deadline_and_leaves_the_next_byte_alone() {
        let prefix = *b"rrp\x01";
        let (mut write, mut read) = duplex(8);
        let start = Instant::now();
        let slow = async {
            tokio::time::sleep(PREFIX_WITHIN / 2).await;
            write.write_all(&prefix[..1]).await.unwrap();
        };
        let ((), timed_out) = tokio::join!(slow, discriminate(&mut read, prefix));
        assert_eq!(timed_out.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(start.elapsed(), PREFIX_WITHIN);

        let (mut write, mut read) = duplex(1);
        let split = async {
            write.write_all(&prefix).await.unwrap();
            write.write_u8(10).await.unwrap();
        };
        let ((), found) = tokio::join!(split, discriminate(&mut read, prefix));
        assert_eq!(found.unwrap(), None);
        assert_eq!(read.read_u8().await.unwrap(), 10);
        write.write_u8(b'{').await.unwrap();
        assert_eq!(discriminate(&mut read, prefix).await.unwrap(), Some(b'{'));
    }
}
