//! A unidirectional stream carries one subscription in order. Each frame identifies its subscription, so an old
//! stream finishing after a new one starts can't update the new subscription.

use std::io;
use std::sync::Arc;

use connection_iroh::{Connection, RecvStream};
use protocol::frame;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;

/// Keep room for streams still finishing after a subscription stopped. Additional subscriptions can use the
/// control stream as they do on a connection without streams.
pub const MAX_FEEDS: usize = 48;

/// The one-way streams this peer sends on a connection. Count a feed until its writer finishes, even if its
/// subscription has already ended. Subscriptions sent on control need no slot.
pub struct Feeds {
    connection: Connection,
    slots: Arc<Semaphore>,
}

impl Feeds {
    pub fn new(connection: Connection) -> Self {
        Self { connection, slots: Arc::new(Semaphore::new(MAX_FEEDS)) }
    }

    /// Choose the stream once, before sending the first frame. When there's no room, the whole feed stays
    /// on control so its next frame can't overtake one still on the way.
    pub fn open<T: Send + 'static, F: Serialize + 'static>(
        &self,
        capacity: usize,
        frame_of: fn(&T) -> &F,
    ) -> Option<mpsc::Sender<T>> {
        let slot = self.slots.clone().try_acquire_owned().ok()?;
        let (frames, queued) = mpsc::channel(capacity);
        let connection = self.connection.clone();
        tokio::spawn(async move {
            send(connection, queued, frame_of).await;
            drop(slot);
        });
        Some(frames)
    }

    /// A missing update would leave the receiver with stale data until it reconnects.
    pub fn lost(&self) {
        self.connection.close(0u32.into(), b"lost a feed");
    }
}

/// Keep the permit in each queued item through the write, so a terminal sends only its newest picture under load.
async fn send<T: Send, F: Serialize>(connection: Connection, mut queued: mpsc::Receiver<T>, frame_of: fn(&T) -> &F) {
    let Some(mut next) = queued.recv().await else { return };
    let Ok(mut stream) = connection.open_uni().await else { return };
    loop {
        let Ok(line) = frame::encode(frame_of(&next)) else {
            connection.close(0u32.into(), b"couldn't encode a feed");
            return;
        };
        if stream.write_all(&line).await.is_err() {
            connection.close(0u32.into(), b"couldn't write a feed");
            return;
        }
        drop(next);
        let Some(item) = queued.recv().await else { break };
        next = item;
    }
    let _ = stream.finish();
}

/// Losing a feed while subscribed would leave a client looking at stale data. End the link on a reset so the
/// existing reconnect path resumes each log from its last event and requests a fresh terminal picture.
pub async fn receive<T, F>(connection: Connection, take: F)
where
    T: DeserializeOwned + Send + 'static,
    F: Fn(T) -> bool + Send + Sync + 'static,
{
    let take = Arc::new(take);
    let mut feeds = JoinSet::new();
    while let Ok(stream) = connection.accept_uni().await {
        while feeds.try_join_next().is_some() {}
        let (connection, take) = (connection.clone(), take.clone());
        feeds.spawn(async move {
            if read(stream, take).await.is_err() {
                connection.close(0u32.into(), b"lost a feed");
            }
        });
    }
}

async fn read<T: DeserializeOwned, F: Fn(T) -> bool + Send + Sync + 'static>(
    stream: RecvStream,
    take: Arc<F>,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        frame::clear_buffer(&mut line);
        let mut limited = (&mut reader).take(frame::MAX_FRAME_BYTES as u64 + 1);
        let size = limited.read_until(b'\n', &mut line).await?;
        if size == 0 {
            return Ok(());
        }
        if size > frame::MAX_FRAME_BYTES || !line.ends_with(b"\n") {
            return Err(io::Error::other("incomplete feed frame"));
        }
        // A client's only runtime thread also drives iroh. Decoding a long log, or telling the hub a subscription
        // fell behind, must leave that thread free.
        let take = take.clone();
        line = tokio::task::spawn_blocking(move || {
            let item = frame::decode(&line)?;
            if !take(item) {
                return Err(io::Error::other("unexpected frame on a feed"));
            }
            Ok(line)
        })
        .await??;
    }
}
