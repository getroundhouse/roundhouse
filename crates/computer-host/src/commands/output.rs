use std::collections::VecDeque;

use parking_lot::Mutex;
use protocol::computer::{MAX_OUTPUT_BYTES, Output};
use tokio::io::{AsyncRead, AsyncReadExt as _};

/// The end of what a command wrote to one stream, since the end is what says how it went.
#[derive(Default)]
pub(super) struct Tail(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    bytes: VecDeque<u8>,
    dropped: bool,
}

impl Tail {
    /// Until the stream closes.
    pub(super) async fn fill(&self, stream: Option<impl AsyncRead + Unpin>) {
        let Some(mut stream) = stream else { return };
        let mut buffer = vec![0; 16 * 1024];
        while let Ok(read @ 1..) = stream.read(&mut buffer).await {
            self.0.lock().push(&buffer[..read]);
        }
    }

    /// What it has so far, and whether some was dropped.
    pub(super) fn take(&self) -> (Output, bool) {
        let kept = std::mem::take(&mut *self.0.lock());
        (Output::new(kept.bytes.into()), kept.dropped)
    }
}

impl Kept {
    fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes);
        let over = self.bytes.len().saturating_sub(MAX_OUTPUT_BYTES);
        self.bytes.drain(..over);
        self.dropped |= over > 0;
    }
}
