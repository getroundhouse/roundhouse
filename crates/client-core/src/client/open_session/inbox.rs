use protocol::client::{ApiError, ErrorCode};
use rrpc::{Error, Message, Read, Update};

use crate::{ClientError, Connection, Result, Scheduled};

/// A slow view can hold one delivery per watch. Dropping the inbox cancels
/// the task and leaves any late delivery on the old connection's queue.
pub(super) struct Inbox<T> {
    _task: Scheduled,
    pub(super) received: bool,
    items: flume::Receiver<Result<T>>,
}

pub(super) struct Output<T> {
    send: flume::Sender<Result<T>>,
    wake: flume::WeakSender<()>,
}

impl<T> Output<T> {
    pub(super) async fn send(&self, value: Result<T>) -> Result<()> {
        self.send.send_async(value).await.map_err(|_| ClientError::Disconnected)?;
        let _ = self.wake.upgrade().ok_or(ClientError::Disconnected)?.try_send(());
        Ok(())
    }
}

impl<T: Send + 'static> Inbox<T> {
    pub(super) fn start<F: Future<Output = Result<()>> + Send + 'static>(
        connection: &Connection,
        wake: flume::WeakSender<()>,
        run: impl FnOnce(Output<T>) -> F,
    ) -> Result<Self> {
        let (send, items) = flume::bounded(1);
        let task = run(Output { send: send.clone(), wake: wake.clone() });
        let scheduled = connection.ready_application()?.schedule(Box::pin(async move {
            if let Err(error) = task.await {
                let _ = Output { send, wake }.send(Err(error)).await;
            }
        }))?;
        Ok(Self { _task: scheduled, items, received: false })
    }

    pub(super) fn take(&mut self) -> Result<Option<T>> {
        let delivery = self.items.try_recv().ok().transpose()?;
        self.received |= delivery.is_some();
        Ok(delivery)
    }
}

pub(super) type Watch<S, U> = Inbox<(Update<S, U>, u64)>;

impl<S: Message, U: Message> Watch<S, U> {
    pub(super) fn watch(connection: &Connection, wake: flume::WeakSender<()>, read: Read<S, U>) -> Result<Self> {
        Self::start(connection, wake, |out| async move {
            let (first, mut updates) = read.watch().await.map_err(watch_error)?.into_parts();
            out.send(Ok((Update::Replace(first), updates.through()))).await?;
            loop {
                let next = updates.next().await.map_err(watch_error)?;
                out.send(Ok((next, updates.through()))).await?;
            }
        })
    }
}

pub(super) fn watch_error(error: Error) -> ClientError {
    if error == Error::Expired {
        ApiError::new(ErrorCode::NotFound, "chat no longer exists").into()
    } else {
        error.into()
    }
}
