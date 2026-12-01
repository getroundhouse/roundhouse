use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use super::answering::{Answers, Serving};

/// Letting go of it stops it.
pub(crate) struct Listening<H> {
    ended: flume::Receiver<Ended<H>>,
    stop: flume::Sender<()>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ended<H> {
    Heard(H),
    TimedOut,
}

impl<H> Listening<H> {
    /// How listening ended, sent once, for a task to wait on. Nothing comes once it's been let go of.
    pub(crate) fn ended(&self) -> flume::Receiver<Ended<H>> {
        self.ended.clone()
    }
}

impl<H> Drop for Listening<H> {
    fn drop(&mut self) {
        // Full only once what it listened for has stopped it already.
        let _ = self.stop.try_send(());
    }
}

pub(super) fn start<H: Send + 'static>(
    listener: TcpListener,
    address: SocketAddr,
    answers: Answers<H>,
    limit: Duration,
) -> io::Result<Listening<H>> {
    let (heard, ended) = flume::bounded(1);
    let (stop, stopped) = flume::bounded(1);
    let serving = Arc::new(Serving { answers, ended: AtomicBool::new(false), heard, stop: stop.clone() });
    let accepting = Arc::clone(&serving);
    thread::Builder::new().name("loopback".to_string()).spawn(move || accept(&listener, &accepting))?;
    thread::Builder::new()
        .name("loopback-limit".to_string())
        .spawn(move || watch(&stopped, limit, &serving, address))?;
    Ok(Listening { ended, stop })
}

/// Each on a thread of its own, so one the browser opens ahead and sends nothing on holds up none of the others.
fn accept<H: Send + 'static>(listener: &TcpListener, serving: &Arc<Serving<H>>) {
    for stream in listener.incoming() {
        if serving.ended.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else { continue };
        let serving = Arc::clone(serving);
        // One that can't be answered is let go of, as a browser would see a busy server do.
        let _ = thread::Builder::new().name("loopback-answer".to_string()).spawn(move || serving.answer(stream));
    }
}

/// Wakes the listener at `address` after, so it sees it has ended.
fn watch<H>(stopped: &flume::Receiver<()>, limit: Duration, serving: &Serving<H>, address: SocketAddr) {
    let timed_out = matches!(stopped.recv_timeout(limit), Err(flume::RecvTimeoutError::Timeout));
    if !serving.ended.swap(true, Ordering::SeqCst) && timed_out {
        let _ = serving.heard.try_send(Ended::TimedOut);
    }
    // Refused once the listener has gone, which is fine, since there's nothing left to wake.
    let _ = TcpStream::connect(address);
}
