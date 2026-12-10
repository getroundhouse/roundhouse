//! Cross-platform in-memory byte pipe bridging synchronous `client_core::Transport` (`Read + Write + Ends`) directly
//! to asynchronous `tokio::io::AsyncRead + AsyncWrite`, with zero sockets or platform-specific code.

use std::io::{self, Read, Write};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use client_core::{Ends, Transport};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;

/// Creates a connected pair of `(client_transport, server_read, server_write)`.
pub fn byte_pipe() -> (Transport, AsyncPipeReader, AsyncPipeWriter) {
    let (c2s_tx, c2s_rx) = mpsc::unbounded_channel();
    let (s2c_tx, s2c_rx) = mpsc::unbounded_channel();
    let closed = Arc::new(AtomicBool::new(false));

    let client_read = PipeReader { rx: s2c_rx, pending: Vec::new(), offset: 0, closed: Arc::clone(&closed) };
    let client_write = PipeWriter { tx: c2s_tx.clone(), closed: Arc::clone(&closed) };
    let ends = PipeEnds { closed: Arc::clone(&closed), c2s_wake: c2s_tx, s2c_wake: s2c_tx.clone() };
    let transport = Transport::new(client_read, client_write, ends);

    let server_read = AsyncPipeReader { rx: c2s_rx, pending: Vec::new(), offset: 0, closed: Arc::clone(&closed) };
    let server_write = AsyncPipeWriter { tx: s2c_tx, closed };
    (transport, server_read, server_write)
}

struct PipeEnds {
    closed: Arc<AtomicBool>,
    c2s_wake: mpsc::UnboundedSender<Vec<u8>>,
    s2c_wake: mpsc::UnboundedSender<Vec<u8>>,
}

impl Ends for PipeEnds {
    fn end(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.s2c_wake.send(Vec::new());
        let _ = self.c2s_wake.send(Vec::new());
    }

    fn on_this_machine(&self) -> bool {
        true
    }
}

struct PipeReader {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    pending: Vec<u8>,
    offset: usize,
    closed: Arc<AtomicBool>,
}

impl Read for PipeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if self.offset < self.pending.len() {
                let take = (self.pending.len() - self.offset).min(buf.len());
                buf[..take].copy_from_slice(&self.pending[self.offset..self.offset + take]);
                self.offset += take;
                if self.offset == self.pending.len() {
                    self.pending.clear();
                    self.offset = 0;
                }
                return Ok(take);
            }
            if self.closed.load(Ordering::Acquire) {
                return Ok(0);
            }
            match self.rx.blocking_recv() {
                Some(chunk) if !chunk.is_empty() => {
                    self.pending = chunk;
                    self.offset = 0;
                }
                Some(_) | None => return Ok(0),
            }
        }
    }
}

struct PipeWriter {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    closed: Arc<AtomicBool>,
}

impl Write for PipeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "in-memory pipe closed"));
        }
        if buf.is_empty() {
            return Ok(0);
        }
        self.tx.send(buf.to_vec()).map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "in-memory pipe closed"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeWriter {
    fn drop(&mut self) {
        let _ = self.tx.send(Vec::new());
    }
}

pub struct AsyncPipeReader {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    pending: Vec<u8>,
    offset: usize,
    closed: Arc<AtomicBool>,
}

impl AsyncRead for AsyncPipeReader {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            if self.offset < self.pending.len() {
                let take = (self.pending.len() - self.offset).min(buf.remaining());
                buf.put_slice(&self.pending[self.offset..self.offset + take]);
                self.offset += take;
                if self.offset == self.pending.len() {
                    self.pending.clear();
                    self.offset = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if self.closed.load(Ordering::Acquire) {
                return Poll::Ready(Ok(()));
            }
            match self.rx.poll_recv(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Some(chunk)) if !chunk.is_empty() => {
                    self.pending = chunk;
                    self.offset = 0;
                }
                Poll::Ready(Some(_) | None) => return Poll::Ready(Ok(())),
            }
        }
    }
}

pub struct AsyncPipeWriter {
    tx: mpsc::UnboundedSender<Vec<u8>>,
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
