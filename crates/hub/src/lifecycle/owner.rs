use std::sync::Arc;

use protocol::model::{SetupAttempt, WorkspaceId};
use tokio::sync::{Mutex, Notify, mpsc, oneshot, watch};

use super::{Attempt, Evidence, Input, Phase, Risks, View};
use crate::hub::WorkspaceChats;
use crate::scheduling::{SubmitError, blocking};
use crate::store::{Judged, Store};

pub struct Change {
    pub view: View,
    /// The workspace's record changed, so clients need to hear.
    pub announce: bool,
    pub(crate) setup_changed: bool,
    pub warning: Option<Risks>,
    pub news: Judged,
}

type Reply = oneshot::Sender<Result<Option<Change>, SubmitError>>;

#[derive(Clone)]
pub struct WorkspaceHandle {
    asks: mpsc::Sender<(Input, Reply)>,
    observer: Observer,
    initial: View,
    moving: Arc<Mutex<()>>,
}

#[derive(Clone)]
pub(crate) struct Observer {
    pub(crate) view: watch::Receiver<View>,
    pub(crate) recorded: Arc<Notify>,
}

impl WorkspaceHandle {
    pub fn view(&self) -> watch::Receiver<View> {
        self.observer.view.clone()
    }

    /// The action and setup an earlier hub left under way, without any this one has claimed since.
    pub(crate) fn left(&self) -> (Option<Attempt>, Option<SetupAttempt>) {
        let (before, now) = (self.initial, *self.observer.view.borrow());
        let action = before.action().map(|a| a.id).filter(|id| now.action().is_some_and(|a| a.id == *id));
        (action, before.setup_attempt().filter(|id| now.setup_attempt() == Some(*id)))
    }

    /// Held by whoever is seeing a move through.
    pub(crate) fn moving(&self) -> Arc<Mutex<()>> {
        self.moving.clone()
    }

    pub(crate) fn observe(&self) -> Observer {
        self.observer.clone()
    }

    /// A stale result or a competing request gets no change. Losing the caller never cancels a write.
    pub async fn apply(&self, input: Input) -> Result<Option<Change>, SubmitError> {
        let (saved, answer) = oneshot::channel();
        self.asks.send((input, saved)).await.map_err(|_| SubmitError::Closing)?;
        answer.await.map_err(|_| SubmitError::Closing)?
    }
}

pub(crate) struct Running {
    pub(crate) handle: WorkspaceHandle,
    end: watch::Sender<()>,
}

impl Running {
    pub(crate) async fn start(
        store: Arc<Store>,
        id: WorkspaceId,
        schedulers: WorkspaceChats,
    ) -> Result<Self, SubmitError> {
        let reader = store.clone();
        let workspace = id.clone();
        let initial = blocking(move || reader.lifecycle(&workspace)).await?;
        let (published, view) = watch::channel(initial);
        let (asks, mut asked) = mpsc::channel::<(Input, Reply)>(16);
        let (end, mut ending) = watch::channel(());
        let observer = Observer { view, recorded: Arc::default() };
        let chats = observer.clone();
        tokio::spawn(async move {
            let mut stopping = false;
            loop {
                let stop = published.borrow().stopping();
                if stop && !stopping {
                    // A failure is tried again at the next input, since the workspace waits for every chat.
                    if let Err(error) = schedulers.wake(&store, &id, chats.clone()).await {
                        tracing::warn!(name: "workspace.wake_failed", workspace = %id, %error, "Couldn't wake the chats to stop");
                    } else {
                        stopping = true;
                    }
                }
                stopping &= stop;
                let recording = published.borrow().action().is_some_and(|a| a.phase == Phase::Recording);
                let (input, reply) = tokio::select! {
                    () = chats.recorded.notified(), if recording => (Input::RecheckChats, None),
                    _ = ending.changed(), if !asked.is_closed() => {
                        asked.close();
                        continue;
                    }
                    request = asked.recv() => match request {
                        None => break,
                        Some((input, saved)) => (input, Some(saved)),
                    },
                };
                let (writer, workspace) = (store.clone(), id.clone());
                let scheduled = schedulers.clone();
                let changed = blocking(move || {
                    let fresh =
                        matches!(input, Input::Observed(_, Evidence::Inspected { .. })).then(|| scheduled.fresh());
                    writer.advance_workspace(&workspace, input, fresh.as_ref())
                })
                .await;
                if let Ok(Some(change)) = &changed {
                    published.send_replace(change.view);
                }
                if let Some(saved) = reply {
                    let _ = saved.send(changed.map_err(Into::into));
                } else if let Err(error) = changed {
                    tracing::warn!(name: "workspace.check_failed", workspace = %id, %error, "Couldn't check the chats");
                }
            }
        });
        Ok(Self { handle: WorkspaceHandle { asks, observer, initial, moving: Arc::default() }, end })
    }

    pub(crate) async fn finish(&self) {
        self.end.send_replace(());
        let mut view = self.handle.view();
        while view.changed().await.is_ok() {}
    }
}
