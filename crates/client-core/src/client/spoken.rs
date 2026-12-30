use std::sync::Arc;
use std::time::Duration;

use protocol::client::reader::{Body, Document, Field, Item, ItemId, Part};
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::{Delta, MAX_SIDE, Snapshot, Window};
use protocol::client_to_hub::INITIAL_READ;
use protocol::event::ContentBlock;
use protocol::model::{ChatId, InteractionMode, Seq};
use rrpc::{Error, Update, Updates};

use super::passages::full_part;
use crate::transcript_log::TranscriptLog;
use crate::{Hub, Reply};

/// The voice follows the end even while the person scrolls. Dropping it cancels the watch and any recovery reads.
pub(crate) struct Spoken {
    _watch: Reply<()>,
    pub(crate) changes: flume::Receiver<SpeechBatch>,
}

pub(crate) struct SpeechBatch {
    pub(crate) log: Arc<TranscriptLog>,
    /// Items pushed out of the latest window before the voice could read them.
    pub(crate) earlier: Vec<Arc<Item>>,
}

impl Spoken {
    pub(crate) fn start(hub: &Hub, chat: ChatId, after: Option<Seq>) -> Self {
        let (send, changes) = flume::bounded(1);
        let document = Document { chat, child: None };
        let watch = hub.schedule_read(|client| async move {
            let client = TranscriptsClient::new(client);
            let read = client.follow(document.clone(), Window::LATEST);
            let (first, mut updates) = read.watch().await?.into_parts();
            // Deliver the opening tail separately so an unfinished reply is skipped when listening starts.
            let mut through = after.unwrap_or(first.through);
            let mut log = opening(first);
            loop {
                let mut earlier = Vec::new();
                if log.complete() && log.through() > through {
                    earlier = recover(&client, &document, &log, through).await?;
                    let end = log.items().len();
                    expand(&client, &document, Arc::make_mut(&mut log), through, end).await?;
                    through = log.through();
                }
                let batch = SpeechBatch { log: log.clone(), earlier };
                send.send_async(batch).await.map_err(|_| Error::Disconnected)?;
                advance(&document, &mut updates, &mut log).await?;
            }
        });
        Self { _watch: watch, changes }
    }
}

fn opening(first: Snapshot) -> Arc<TranscriptLog> {
    let mut log = TranscriptLog::default();
    log.opening(first.writing, first.through);
    Arc::new(log)
}

async fn advance(
    document: &Document,
    updates: &mut Updates<Snapshot, Delta>,
    log: &mut Arc<TranscriptLog>,
) -> rrpc::Result<()> {
    match updates.next().await? {
        Update::Replace(first) => *log = opening(first),
        Update::Value(delta) => {
            Arc::make_mut(log).deliver(document, delta)?;
        }
        Update::Progress => {
            Arc::make_mut(log).progress(Seq::new(updates.through()));
        }
    }
    Ok(())
}

// A queued prompt can move past newer replies. Only a fixed item proves we reached the last read sequence.
fn anchor(log: &TranscriptLog, after: Seq) -> Option<ItemId> {
    if !log.earlier()
        || log.items().iter().any(|i| i.order.id.seq <= after && !matches!(i.body, Body::UserPrompt { .. }))
    {
        return None;
    }
    Some(log.items().first()?.order.id)
}

async fn recover(
    client: &TranscriptsClient,
    document: &Document,
    latest: &TranscriptLog,
    after: Seq,
) -> rrpc::Result<Vec<Arc<Item>>> {
    let mut earlier = Vec::new();
    let mut next = anchor(latest, after);
    while let Some(item) = next {
        // Overlap by one block. A single saved message can span several windows.
        let window = Window::Around { item, before: MAX_SIDE, after: 0, filter: Window::LATEST.filter() };
        let mut page = retry(|| load_page(client, document, window)).await?;
        if page.items().last().is_none_or(|last| last.order.id != item) {
            return Err(Error::Malformed);
        }
        next = anchor(&page, after);
        if next == Some(item) {
            return Err(Error::Malformed);
        }
        let end = page.items().len() - 1;
        expand(client, document, Arc::make_mut(&mut page), after, end).await?;
        earlier.extend(page.items()[..end].iter().rev().cloned());
    }
    earlier.reverse();
    Ok(earlier)
}

async fn load_page(
    client: &TranscriptsClient,
    document: &Document,
    window: Window,
) -> rrpc::Result<Arc<TranscriptLog>> {
    let read = async {
        let (first, mut updates) = client.follow(document.clone(), window).watch().await?.into_parts();
        let mut page = opening(first);
        while !page.complete() {
            advance(document, &mut updates, &mut page).await?;
        }
        Ok(page)
    };
    tokio::time::timeout(INITIAL_READ, read).await.map_err(|_| Error::Timeout)?
}

async fn expand(
    client: &TranscriptsClient,
    document: &Document,
    log: &mut TranscriptLog,
    after: Seq,
    end: usize,
) -> rrpc::Result<()> {
    for index in 0..end {
        let item = &log.items()[index];
        if item.order.id.seq <= after
            || item.interaction != InteractionMode::Conversation
            || !matches!(item.body, Body::Assistant { message_id: Some(_), block: Some(ContentBlock::Text { .. }), .. })
        {
            continue;
        }
        let Some(partial) = item.partials.iter().find(|p| p.field == Field::Body) else { continue };
        let part =
            Part { document: document.clone(), item: item.order.id, field: Field::Body, version: partial.version };
        let text = retry(|| full_part(client, part.clone(), partial.bytes)).await?;
        if !log.restore(&part, text) {
            return Err(Error::Malformed);
        }
    }
    Ok(())
}

async fn retry<T, F: Future<Output = rrpc::Result<T>>>(read: impl Fn() -> F) -> rrpc::Result<T> {
    // A quiet chat may never send another update. Match the transcript reader's delays, repeating the longest.
    const FIRST: Duration = Duration::from_secs(1);
    const MAX: Duration = Duration::from_secs(4);
    let mut delay = FIRST;
    loop {
        let result = read().await;
        if !matches!(
            result,
            Err(Error::Timeout | Error::Unavailable | Error::Overloaded | Error::Internal | Error::Disconnected)
        ) {
            return result;
        }
        #[expect(clippy::disallowed_methods, reason = "Pace retries while the hub is busy")]
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(MAX);
    }
}
