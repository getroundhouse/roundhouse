use std::future::pending;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use hub_scheduling::PreparedFor;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::SessionId;
use protocol::prompt::ModelSelection;

use crate::hub::{Hub, ToPrepare};
use crate::store::LaunchLogin;
use crate::worker_link::WorkerLinkId;

/// Longer than any command to the worker can take, so none sent before a chat connected again is still on its way.
const BEFORE_TRYING_AGAIN: Duration = Duration::from_secs(5);
const AFTER_A_FAILED_START: Duration = Duration::from_secs(30);

type Errand<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What a chat has the hub do while it waits, one of each at a time. An errand that's no longer wanted is dropped, and
/// each is safe to drop anywhere and do again.
#[derive(Default)]
pub(super) struct Errands {
    reaching: Option<(Reach, Errand<Option<ApiError>>)>,
    preparing: Option<(Wanted, Errand<Result<LaunchLogin, ApiError>>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Only one that's already connected.
    IfUp,
    Started,
    /// As `Started`, once some time has passed since that failed.
    Later,
}

/// What's to be prepared for, on the connection it's to go on.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) what: PreparedFor,
    pub(super) selection: ModelSelection,
    pub(super) link: WorkerLinkId,
}

pub(super) enum Done {
    Prepared(Wanted, LaunchLogin),
    /// The person's to put right, so it fails instead of being tried again.
    Unprepared(PreparedFor, ApiError),
    NoWorker(ApiError),
}

impl Errands {
    /// For a chat that opens, since a worker can already be connected.
    pub(super) fn look_for_a_worker(&mut self, hub: Arc<Hub>, chat: SessionId) {
        self.reaching = Some((Reach::IfUp, Box::pin(connect(hub, chat, Reach::IfUp, Duration::ZERO))));
    }

    /// Finds or starts one for as long as it's wanted.
    pub(super) fn want_a_worker(&mut self, hub: Arc<Hub>, chat: SessionId) {
        if !matches!(self.reaching, Some((Reach::Started | Reach::Later, _))) {
            self.reaching = Some((Reach::Started, Box::pin(connect(hub, chat, Reach::Started, Duration::ZERO))));
        }
    }

    /// For a Stop, which nobody asks for again.
    pub(super) fn want_a_worker_later(&mut self, hub: Arc<Hub>, chat: SessionId) {
        self.reaching = Some((Reach::Later, Box::pin(connect(hub, chat, Reach::Started, AFTER_A_FAILED_START))));
    }

    pub(super) fn needs_no_worker(&mut self) {
        self.reaching.take_if(|(reach, _)| *reach != Reach::IfUp);
    }

    pub(super) fn want_prepared(&mut self, hub: Arc<Hub>, wanted: Wanted, asked: ToPrepare) {
        if self.preparing.as_ref().is_none_or(|(under_way, _)| *under_way != wanted) {
            let preparing = Box::pin(prepare(hub, wanted.link, asked));
            self.preparing = Some((wanted, preparing));
        }
    }

    pub(super) fn needs_nothing_prepared(&mut self) {
        self.preparing = None;
    }

    /// Never returns while there's nothing under way. Safe to drop.
    pub(super) async fn next(&mut self) -> Done {
        loop {
            let reached = async {
                let Some((_, reaching)) = &mut self.reaching else { return pending().await };
                reaching.await
            };
            let prepared = async {
                let Some((wanted, preparing)) = &mut self.preparing else { return pending().await };
                (wanted.clone(), preparing.await)
            };
            tokio::select! {
                failed = reached => {
                    self.reaching = None;
                    if let Some(error) = failed {
                        return Done::NoWorker(error);
                    }
                }
                (wanted, prepared) = prepared => {
                    self.preparing = None;
                    return match prepared {
                        Ok(login) => Done::Prepared(wanted, login),
                        Err(error) => Done::Unprepared(wanted.what, error),
                    };
                }
            }
        }
    }
}

/// Returns why there can be no worker. The connection itself arrives as any other does, which ends the errand.
#[expect(clippy::disallowed_methods, reason = "the pace a chat tries its worker again after it couldn't connect")]
async fn connect(hub: Arc<Hub>, chat: SessionId, reach: Reach, after: Duration) -> Option<ApiError> {
    tokio::time::sleep(after).await;
    loop {
        if let Err(error) = hub.connect_to_worker(&chat, reach == Reach::Started).await {
            return Some(error);
        }
        if reach == Reach::IfUp {
            return None;
        }
        tokio::time::sleep(BEFORE_TRYING_AGAIN).await;
    }
}

/// Tries again for as long as the worker can't be asked, since a chat that loses its connection drops this.
#[expect(clippy::disallowed_methods, reason = "the pace a worker is asked again to prepare a chat")]
async fn prepare(hub: Arc<Hub>, link: WorkerLinkId, asked: ToPrepare) -> Result<LaunchLogin, ApiError> {
    loop {
        match hub.prepare_chat(link, &asked).await {
            Err(error) if error.code == ErrorCode::Unavailable => tokio::time::sleep(BEFORE_TRYING_AGAIN).await,
            done => return done,
        }
    }
}
