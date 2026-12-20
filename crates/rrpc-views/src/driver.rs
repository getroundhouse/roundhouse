use std::future::poll_fn;
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;

use flume::Receiver;
use rrpc::{Apply, Generation, Message, Result, Task, Update, Updates, Watch};

use crate::view::Publisher;
use crate::{Plan, View};

impl<S: Message + Sync> View<S> {
    /// Fence the previous driver synchronously. Schedule the returned future on
    /// the host executor. A new session honors only the new read's explicit floor.
    pub fn connect<U: Message>(&self, plan: Plan<S, U>) -> impl Future<Output = ()> + Send + 'static
    where
        S: Apply<U>,
    {
        let (mut publisher, stopped) = self.begin();
        drive(stopped, async move {
            let watch = match plan.0.watch().await {
                Ok(watch) => watch,
                Err(error) => return publisher.fail(error),
            };
            if let Ok(follow) = publisher.follow(watch) {
                follow.await;
            }
        })
    }
}

pub(crate) async fn drive(stopped: Receiver<()>, work: impl Future<Output = ()>) {
    let mut stop = pin!(stopped.recv_async());
    let mut work = pin!(work);
    poll_fn(|cx| {
        if stop.as_mut().poll(cx).is_ready() {
            return Poll::Ready(());
        }
        work.as_mut().poll(cx)
    })
    .await;
}

impl<S: Message + Sync> Publisher<S> {
    pub(crate) fn follow<U: Message>(mut self, watch: Watch<S, U>) -> Result<impl Future<Output = ()> + Send>
    where
        S: Apply<U>,
    {
        let (initial, updates) = watch.into_parts();
        let value = Arc::new(initial);
        let source = self.baseline(&value, &updates).inspect_err(|e| self.fail(*e))?;
        Ok(async move {
            if let Err(error) = self.changes(value, updates, source).await {
                self.fail(error);
            }
        })
    }

    fn baseline<U: Message>(&self, value: &Arc<S>, updates: &Updates<S, U>) -> Result<Arc<dyn Generation>>
    where
        S: Apply<U>,
    {
        let source = updates.generation()?;
        if source.current() {
            value.validate(updates.through())?;
            self.publish(value.clone(), updates.through(), &source);
        }
        Ok(source)
    }

    async fn changes<U: Message>(
        &self,
        mut value: Arc<S>,
        mut updates: Updates<S, U>,
        mut source: Arc<dyn Generation>,
    ) -> Result<()>
    where
        S: Apply<U>,
    {
        loop {
            let generation = source;
            let mut ended = Some(generation.ended());
            loop {
                let update = self.next(&mut ended, updates.next()).await?;
                let through = updates.through();
                match update {
                    Update::Replace(fresh) => {
                        value = Arc::new(fresh);
                        source = self.baseline(&value, &updates)?;
                        break;
                    }
                    // The transport can have one old update buffered at the start of recovery.
                    Update::Value(_) | Update::Progress if !generation.current() => continue,
                    Update::Value(change) => Arc::make_mut(&mut value).apply(change, through)?,
                    Update::Progress => Arc::make_mut(&mut value).progress(through)?,
                }
                self.publish(value.clone(), through, &generation);
            }
        }
    }

    // Notify even when recovery has no new data. Keep polling the same read so a
    // change in freshness cannot cancel delivery.
    async fn next<T>(&self, ended: &mut Option<Task<'_, ()>>, read: impl Future<Output = Result<T>>) -> Result<T> {
        let mut next = pin!(read);
        poll_fn(|cx| {
            if let Some(wait) = ended
                && let Poll::Ready(done) = wait.as_mut().poll(cx)
            {
                done?;
                self.stale();
                *ended = None;
            }
            next.as_mut().poll(cx)
        })
        .await
    }
}
