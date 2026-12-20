//! Cross-platform in-memory byte pipe implementing [`Transport`] (`Read + Write + Ends`) over `flume` channels, with
//! zero OS sockets, temp directories, or async runtime dependency.

use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Ends, Transport};

/// Creates a connected in-memory pair of `(client_transport, server_end)`, whose client dialed by no key.
pub fn pipe() -> (Transport, PipeEnd) {
    piped(None)
}

/// Creates a pair as [`pipe`] does, whose client is taken to have dialed as `key`, so it's on the device `key` names.
pub fn pipe_dialed_as(key: &str) -> (Transport, PipeEnd) {
    piped(Some(key.into()))
}

fn piped(key: Option<Arc<str>>) -> (Transport, PipeEnd) {
    let (c2s_tx, c2s_rx) = flume::unbounded();
    let (s2c_tx, s2c_rx) = flume::unbounded();
    let closed = Arc::new(AtomicBool::new(false));

    let client_read = PipeReader::new(s2c_rx, Arc::clone(&closed));
    let client_write = PipeWriter::new(c2s_tx.clone(), Arc::clone(&closed));
    let ends = PipeClose { closed: Arc::clone(&closed), c2s_wake: c2s_tx.clone(), s2c_wake: s2c_tx.clone(), key };
    let transport = Transport::new(client_read, client_write, ends.clone());

    let server = PipeEnd { rx: c2s_rx, tx: s2c_tx, closed, closer: ends };
    (transport, server)
}

/// Raw `flume` channels backing the server end of [`pipe`], for async bridges (such as `test-hub`).
pub struct PipeChannels {
    pub rx: flume::Receiver<Vec<u8>>,
    pub tx: flume::Sender<Vec<u8>>,
    pub closed: Arc<AtomicBool>,
    /// Ends the pipe from this end, as a server going does, waking whichever end waits to read.
    pub closer: PipeClose,
}

/// Server end of an in-memory [`pipe`], usable synchronously (via [`PipeEnd::split`]) or asynchronously (via
/// [`PipeEnd::into_channels`]).
pub struct PipeEnd {
    rx: flume::Receiver<Vec<u8>>,
    tx: flume::Sender<Vec<u8>>,
    closed: Arc<AtomicBool>,
    closer: PipeClose,
}

impl PipeEnd {
    pub fn split(self) -> (PipeReader, PipeWriter, PipeClose) {
        (PipeReader::new(self.rx, Arc::clone(&self.closed)), PipeWriter::new(self.tx, self.closed), self.closer)
    }

    pub fn into_channels(self) -> PipeChannels {
        PipeChannels { rx: self.rx, tx: self.tx, closed: self.closed, closer: self.closer }
    }
}

#[derive(Clone)]
pub struct PipeClose {
    closed: Arc<AtomicBool>,
    c2s_wake: flume::Sender<Vec<u8>>,
    s2c_wake: flume::Sender<Vec<u8>>,
    key: Option<Arc<str>>,
}

impl PipeClose {
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.s2c_wake.send(Vec::new());
        let _ = self.c2s_wake.send(Vec::new());
    }
}

impl Ends for PipeClose {
    fn end(&self) {
        self.close();
    }

    fn client_key(&self) -> Option<String> {
        self.key.as_deref().map(str::to_string)
    }

    fn on_this_machine(&self) -> bool {
        true
    }
}

pub struct PipeReader {
    rx: flume::Receiver<Vec<u8>>,
    pending: Vec<u8>,
    offset: usize,
    closed: Arc<AtomicBool>,
}

impl PipeReader {
    fn new(rx: flume::Receiver<Vec<u8>>, closed: Arc<AtomicBool>) -> Self {
        Self { rx, pending: Vec::new(), offset: 0, closed }
    }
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
            match self.rx.recv() {
                Ok(chunk) if !chunk.is_empty() => {
                    self.pending = chunk;
                    self.offset = 0;
                }
                Ok(_) | Err(_) => return Ok(0),
            }
        }
    }
}

pub struct PipeWriter {
    tx: flume::Sender<Vec<u8>>,
    closed: Arc<AtomicBool>,
}

impl PipeWriter {
    fn new(tx: flume::Sender<Vec<u8>>, closed: Arc<AtomicBool>) -> Self {
        Self { tx, closed }
    }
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
