//! Async adapter over [`client_core::pipe`], bridging the shared cross-platform in-memory `Transport` directly to
//! `tokio::io::AsyncRead + AsyncWrite` with zero sockets or background pump threads.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use client_core::{PipeChannels, PipeClose, Transport};
use flume::r#async::RecvFut;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::wire::CLIENT_KEY;

/// Creates a connected pair of `(client_transport, server_read, server_write)` backed by [`client_core::pipe`], whose
/// client dialed as the harness's key.
pub(crate) fn byte_pipe() -> (Transport, AsyncPipeReader, AsyncPipeWriter) {
    let (transport, server_read, server_write, _) = closable_pipe(CLIENT_KEY);
    (transport, server_read, server_write)
}

/// As [`byte_pipe`], whose client dialed as `key`, with what ends it from the server's end.
pub(crate) fn closable_pipe(key: &str) -> (Transport, AsyncPipeReader, AsyncPipeWriter, PipeClose) {
    let (transport, end) = client_core::pipe_dialed_as(key);
    let PipeChannels { rx, tx, closed, closer } = end.into_channels();
    let server_read =
        AsyncPipeReader { rx, pending_recv: None, pending: Vec::new(), offset: 0, closed: Arc::clone(&closed) };
    let server_write = AsyncPipeWriter { tx, closed };
    (transport, server_read, server_write, closer)
}

pub(crate) struct AsyncPipeReader {
    rx: flume::Receiver<Vec<u8>>,
    pending_recv: Option<RecvFut<'static, Vec<u8>>>,
    pending: Vec<u8>,
    offset: usize,
    closed: Arc<AtomicBool>,
}

impl AsyncRead for AsyncPipeReader {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let this = self.get_mut();
        loop {
            if this.offset < this.pending.len() {
                let take = (this.pending.len() - this.offset).min(buf.remaining());
                buf.put_slice(&this.pending[this.offset..this.offset + take]);
                this.offset += take;
                if this.offset == this.pending.len() {
                    this.pending.clear();
                    this.offset = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if this.closed.load(Ordering::Acquire) {
                return Poll::Ready(Ok(()));
            }
            let fut = this.pending_recv.get_or_insert_with(|| this.rx.clone().into_recv_async());
            match Pin::new(fut).poll(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Ok(chunk)) if !chunk.is_empty() => {
                    this.pending_recv = None;
                    this.pending = chunk;
                    this.offset = 0;
                }
                Poll::Ready(Ok(_) | Err(_)) => {
                    this.pending_recv = None;
                    return Poll::Ready(Ok(()));
                }
            }
        }
    }
}

pub(crate) struct AsyncPipeWriter {
    tx: flume::Sender<Vec<u8>>,
    closed: Arc<AtomicBool>,
}

impl AsyncWrite for AsyncPipeWriter {
    fn poll_write(self: Pin<&mut Self>, _cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        if self.closed.load(Ordering::Acquire) {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::BrokenPipe, "in-memory pipe closed")));
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        match self.tx.send(buf.to_vec()) {
            Ok(()) => Poll::Ready(Ok(buf.len())),
            Err(_) => Poll::Ready(Err(io::Error::new(io::ErrorKind::BrokenPipe, "in-memory pipe closed"))),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.closed.store(true, Ordering::Release);
        let _ = self.tx.send(Vec::new());
        Poll::Ready(Ok(()))
    }
}

impl Drop for AsyncPipeWriter {
    fn drop(&mut self) {
        let _ = self.tx.send(Vec::new());
    }
}
