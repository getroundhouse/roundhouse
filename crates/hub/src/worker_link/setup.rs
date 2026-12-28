use protocol::client::{ApiError, ErrorCode};
use protocol::model::SetupAttempt;
use protocol::worker::setup::{SetupOutcome, SetupRefused, SetupState, SetupWorkspace, WorkspaceSetupClient};
use rrpc::Update;

use super::WorkerLink;
use super::calls::{UnderWay, failed};

impl WorkerLink {
    /// Returns once the worker has the request. The script's end comes from [`setup_outcome`](Self::setup_outcome),
    /// also after an error here with no answer, since the worker may have the request then too.
    pub(crate) async fn start_setup(&self, attempt: SetupAttempt, request: SetupWorkspace) -> Result<(), ApiError> {
        let client = self.service::<WorkspaceSetupClient>()?;
        let started = client.start(attempt, request).await.map_err(failed)?;
        started.map_err(|refused| {
            let code = match refused {
                SetupRefused::Busy => ErrorCode::Conflict,
                SetupRefused::Closed => ErrorCode::Unavailable,
            };
            ApiError::new(code, refused.to_string())
        })
    }

    /// Returns once the worker has been told. The attempt has ended once [`setup_outcome`](Self::setup_outcome) says.
    pub(crate) async fn cancel_setup(&self, attempt: SetupAttempt) -> Result<(), ApiError> {
        self.service::<WorkspaceSetupClient>()?.cancel(attempt).await.map_err(failed)
    }

    /// Waits for the attempt to end. `None` if the worker has no such attempt, as when it's another worker or has
    /// started another since. An error says nothing of the attempt, so ask again on the worker's next link.
    pub(crate) async fn setup_outcome(&self, attempt: SetupAttempt) -> rrpc::Result<Option<SetupOutcome>> {
        // Counted, so the worker isn't taken for idle while its script runs.
        let _under_way = UnderWay::on(self);
        let mut watch = WorkspaceSetupClient::from(self.rpc()?).status().watch().await?;
        let mut state = watch.initial.clone();
        loop {
            match state {
                SetupState::Running(current) if current == attempt => {}
                SetupState::Ended { attempt: ended, outcome } if ended == attempt => return Ok(Some(outcome)),
                SetupState::Idle | SetupState::Running(_) | SetupState::Ended { .. } => return Ok(None),
            }
            state = match watch.next().await? {
                Update::Replace(state) | Update::Value(state) => state,
                Update::Progress => SetupState::Running(attempt),
            };
        }
    }

    /// The end of the log that setup, the archive script and an image build share.
    pub(crate) async fn setup_log(&self) -> Result<String, ApiError> {
        self.service::<WorkspaceSetupClient>()?.log().await.map_err(failed)
    }
}
