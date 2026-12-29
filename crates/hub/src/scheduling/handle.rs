use std::sync::Arc;

use hub_scheduling::{Refusal, SessionView, Submission};
use protocol::attachment::Attachment;
use protocol::client::ApiError;
use protocol::model::{AccountId, AgentKind, ClientMessageId, SessionId, StoppedBy};
#[cfg(any(test, feature = "testing"))]
use protocol::prompt::ModelSelection;
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::sessions::SessionsClient;
use tokio::sync::{Notify, mpsc, oneshot, watch};

use super::connection::Connecting;
use super::dispatch::Dispatch;
use super::link::{Link, Lost};
use crate::session::Transcript;
use crate::store::operations::{Operation, Saved, for_operation};
use crate::store::{InTheWay, Schedule, Store, StoreError, Submitted};
use crate::worker_link::WorkerLink;
#[cfg(any(test, feature = "testing"))]
use crate::worker_link::WorkerLinkId;

#[derive(Debug, thiserror::Error)]
pub enum SubmitError {
    #[error(transparent)]
    Refused(Refusal),
    #[error(transparent)]
    Store(StoreError),
    /// Checked before the chat was asked.
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("the hub is closing")]
    Closing,
}

impl From<StoreError> for SubmitError {
    fn from(error: StoreError) -> Self {
        if let StoreError::Refused(refusal) = error { Self::Refused(refusal) } else { Self::Store(error) }
    }
}

/// Asks the task that owns a chat. It carries on with what it was asked if the caller goes away.
#[derive(Clone)]
pub struct SessionHandle {
    pub(super) asks: mpsc::Sender<Ask>,
    pub(super) view: watch::Receiver<SessionView>,
    pub(super) transcript: Arc<Transcript>,
    pub(super) woken: Arc<Notify>,
}

/// Replies to whoever asked, once it's committed or refused.
type Work = Box<dyn FnOnce(&mut Dispatch, Option<&Link>) + Send>;

pub(super) enum Ask {
    Change(Work),
    /// The sender keeps the chat resident if it reopens, even if the caller goes away before the write.
    Reopen(mpsc::Sender<Ask>, oneshot::Sender<Result<(), StoreError>>),
    Connect(Connecting, oneshot::Sender<Lost>),
    WorkerGone(oneshot::Sender<Result<(), StoreError>>),
    #[cfg(any(test, feature = "testing"))]
    Prepared(ClientMessageId, ModelSelection),
    #[cfg(any(test, feature = "testing"))]
    LetGo(oneshot::Sender<()>),
    Reconsider(oneshot::Sender<()>),
}

/// Each change returns once it's saved, which can be long before the agent hears of it.
impl SessionHandle {
    pub async fn submit(&self, submission: Submission) -> Result<Submitted, SubmitError> {
        self.change(move |store, chat| store.submit_prompt(chat, &submission)).await
    }

    /// Another chat's message, with the files that came with it. `follower` then hears how this chat gets on.
    pub(crate) async fn message(
        &self,
        message: Submission,
        files: Vec<Attachment>,
        follower: Option<SessionId>,
    ) -> Result<(Saved, Prompt<Attachment>), SubmitError> {
        self.change(move |store, chat| {
            let saved = store.receive_message(chat, &message, &files, follower.as_ref())?;
            Ok((saved, message.prompt.with_files(files)))
        })
        .await
    }

    pub async fn edit(&self, prompt: ClientMessageId, text: String, editor: PromptFrom) -> Result<(), SubmitError> {
        self.work(move |dispatch, _| dispatch.edit(&prompt, text, editor)).await
    }

    pub async fn withdraw(&self, prompt: ClientMessageId, by: PromptFrom) -> Result<(), SubmitError> {
        self.change(move |store, chat| store.withdraw_prompt(chat, &prompt, &by)).await
    }

    pub async fn send_now(&self, prompt: ClientMessageId) -> Result<(), SubmitError> {
        self.change(move |store, chat| store.send_prompt_now(chat, &prompt)).await
    }

    /// The chat's work can end some time after this returns.
    pub async fn stop(&self, by: StoppedBy) -> Result<(), SubmitError> {
        self.work(move |dispatch, link| dispatch.stop(by, link)).await
    }

    /// For a used chat.
    pub async fn close(&self) -> Result<(), SubmitError> {
        self.work(|dispatch, link| dispatch.change_closed(true, link)).await
    }

    pub async fn reopen(&self) -> Result<(), SubmitError> {
        let (saved, told) = oneshot::channel();
        self.ask(Ask::Reopen(self.asks.clone(), saved)).await?;
        Ok(told.await.map_err(|_| SubmitError::Closing)??)
    }

    /// Any other change to what the chat decides from. It then decides again. The caller's operation, if it's for one,
    /// gets its receipt in the same commit, so `change` can make only one.
    pub(crate) async fn change<T: Send + 'static>(
        &self,
        change: impl FnOnce(&Store, &mut Schedule) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, SubmitError> {
        self.work(move |dispatch, _| change(&dispatch.store, &mut dispatch.chat)).await
    }

    pub(crate) async fn move_to(
        &self,
        agent: AgentKind,
        account: AccountId,
    ) -> Result<Result<(), InTheWay>, SubmitError> {
        self.change(move |store, chat| store.move_chat(chat, agent, &account)).await
    }

    /// Uses `client` from now on in place of the last. The receiver says when the chat needs another, and closes
    /// without a word if one replaces it first.
    #[cfg(any(test, feature = "testing"))]
    pub async fn connect(&self, client: SessionsClient) -> Result<oneshot::Receiver<Lost>, SubmitError> {
        self.connect_on(WorkerLinkId::next(), client).await
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) async fn connect_on(
        &self,
        link: WorkerLinkId,
        client: SessionsClient,
    ) -> Result<oneshot::Receiver<Lost>, SubmitError> {
        self.attach(Connecting::standalone(link, client)).await
    }

    pub(crate) async fn connect_worker(
        &self,
        link: &WorkerLink,
        client: SessionsClient,
    ) -> Result<oneshot::Receiver<Lost>, SubmitError> {
        self.attach(Connecting::on(link, client)).await
    }

    async fn attach(&self, connecting: Connecting) -> Result<oneshot::Receiver<Lost>, SubmitError> {
        let (lost, told) = oneshot::channel();
        self.ask(Ask::Connect(connecting, lost)).await?;
        Ok(told)
    }

    /// Its provider says so, and that no agent it had is running. A lost connection doesn't say either.
    pub(crate) async fn worker_gone(&self) -> Result<(), SubmitError> {
        let (saved, told) = oneshot::channel();
        self.ask(Ask::WorkerGone(saved)).await?;
        Ok(told.await.map_err(|_| SubmitError::Closing)??)
    }

    /// Stands in for the hub, which gives the worker a prompt's files and launch inputs. A chat with no hub does it for
    /// itself where the prompt has no files and changes no agent.
    #[cfg(any(test, feature = "testing"))]
    pub async fn prepared(&self, prompt: ClientMessageId, selection: ModelSelection) -> Result<(), SubmitError> {
        self.ask(Ask::Prepared(prompt, selection)).await
    }

    /// Leaves its worker, which can then be connected again on the same link with other sessions.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) async fn let_go(&self) -> Result<(), SubmitError> {
        let (done, told) = oneshot::channel();
        self.ask(Ask::LetGo(done)).await?;
        told.await.map_err(|_| SubmitError::Closing)
    }

    /// Has the chat look again at what another chat's commit gave it, without waiting. Several at once are one.
    pub(crate) fn wake(&self) {
        self.woken.notify_one();
    }

    /// For a change outside the chat that it can be waiting for, such as its workspace's setup ending. Returns once
    /// it has decided again.
    pub async fn reconsider(&self) -> Result<(), SubmitError> {
        let (decided, told) = oneshot::channel();
        self.ask(Ask::Reconsider(decided)).await?;
        told.await.map_err(|_| SubmitError::Closing)
    }

    pub fn view(&self) -> watch::Receiver<SessionView> {
        self.view.clone()
    }

    pub(crate) fn transcript(&self) -> &Arc<Transcript> {
        &self.transcript
    }

    /// Its task has ended, as when the chat is deleted or the hub closes.
    pub(crate) async fn ended(&self) {
        let mut view = self.view.clone();
        while view.changed().await.is_ok() {}
    }

    pub(super) async fn work<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Dispatch, Option<&Link>) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, SubmitError> {
        let (saved, told) = oneshot::channel();
        let operation = Operation::current();
        let work = move |dispatch: &mut Dispatch, link: Option<&Link>| {
            let _ = saved.send(for_operation(operation, || work(dispatch, link)));
        };
        self.ask(Ask::Change(Box::new(work))).await?;
        Ok(told.await.map_err(|_| SubmitError::Closing)??)
    }

    async fn ask(&self, ask: Ask) -> Result<(), SubmitError> {
        self.asks.send(ask).await.map_err(|_| SubmitError::Closing)
    }
}
