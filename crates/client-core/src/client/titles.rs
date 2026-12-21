use std::time::Instant;

use protocol::client::sessions::SessionRename;
use protocol::client::titles::{ChatsClient, RenameOutcome, WorkspacesClient};
use protocol::client::workspaces::WorkspaceRename;
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{SessionId, TitleError, WorkspaceId};
use rrpc::{Command, Error};

use super::{ClientError, Connection, Reply, Result};
use crate::Hub;

impl Hub {
    /// Admits on the current ready connection before returning. Dropping the reply stops only observation.
    pub fn rename_workspace(&self, id: WorkspaceId, title: String) -> Reply<()> {
        let until = Instant::now() + RPC_TIMEOUT;
        match self.ready() {
            Ok(connection) => connection.start_workspace_rename(WorkspaceRename { id, title }, until),
            Err(error) => Reply::now(Err(error)),
        }
    }

    pub fn rename_chat(&self, id: SessionId, title: String) -> Reply<()> {
        let until = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.rename_chat(SessionRename { id, title }, until))
    }
}

impl Connection {
    pub fn workspace_rename(&self, id: &WorkspaceId, title: &str) -> Result<()> {
        self.rename_workspace(WorkspaceRename { id: id.clone(), title: title.to_owned() }, Instant::now() + RPC_TIMEOUT)
    }

    pub fn session_rename(&self, id: &SessionId, title: &str) -> Result<()> {
        self.rename_chat(SessionRename { id: id.clone(), title: title.to_owned() }, Instant::now() + RPC_TIMEOUT)
    }

    fn start_workspace_rename(&self, request: WorkspaceRename, until: Instant) -> Reply<()> {
        let app = match self.ready_application() {
            Ok(app) => app,
            Err(error) => return Reply::now(Err(error.into())),
        };
        let Some(runtime) = app.runtime() else {
            return Reply::now(Err(Error::Unsupported.into()));
        };
        let client = app.client(until);
        let mut attempt = self.lasting().recorder.begin::<WorkspaceRename>(false);
        let pending = match WorkspacesClient::new(client).rename(request).enqueue() {
            Ok(pending) => pending,
            Err(error) => {
                let error = ClientError::from(error);
                if let Some(attempt) = &mut attempt {
                    attempt.failed(&error);
                }
                return Reply::now(Err(error));
            }
        };
        let (send, answer) = Reply::channel();
        // Detached so dropping the reply still records attempt timing and timeout; bounded by RPC_TIMEOUT and close.
        drop(
            crate::runtime::spawn_owned(runtime, async move {
                let result = map_rename_outcome(pending.await.map_err(ClientError::from));
                if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
                    attempt.failed(error);
                }
                drop(attempt);
                let _ = send.try_send(result);
            })
            .detach(),
        );
        answer
    }

    fn rename_workspace(&self, request: WorkspaceRename, until: Instant) -> Result<()> {
        let client = self.ready_application()?.client(until);
        self.rename::<WorkspaceRename>(WorkspacesClient::new(client).rename(request))
    }

    fn rename_chat(&self, request: SessionRename, until: Instant) -> Result<()> {
        let client = self.ready_application()?.client(until);
        self.rename::<SessionRename>(ChatsClient::new(client).rename(request))
    }

    fn rename<R>(&self, call: Command<RenameOutcome>) -> Result<()> {
        let mut attempt = self.lasting().recorder.begin::<R>(false);
        let result = call.enqueue().and_then(rrpc::CommandReply::wait).map_err(ClientError::from);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(error);
        }
        drop(attempt);
        map_rename_outcome(result)
    }
}

fn map_rename_outcome(result: Result<RenameOutcome>) -> Result<()> {
    match result? {
        RenameOutcome::Renamed => Ok(()),
        RenameOutcome::Missing => Err(ApiError::new(ErrorCode::NotFound, "The record no longer exists.").into()),
        RenameOutcome::EmptyTitle => Err(ApiError::from(TitleError::Empty).into()),
        RenameOutcome::TitleTooLong { maximum } => {
            let most = usize::try_from(maximum).map_err(|_| Error::Malformed)?;
            Err(ApiError::from(TitleError::TooLong { most }).into())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread::ThreadId;
    use std::time::Duration;

    use protocol::client::v7::ClientToHub;
    use rrpc::{Link, Pending};

    use super::*;
    use crate::client::application::UNWAITED_ON_QUIT;
    use crate::stand_in_hub;

    struct Sent {
        thread: ThreadId,
        request: rrpc::Request,
        reply: flume::Sender<rrpc::Result<Vec<u8>>>,
    }

    struct RenamePeer(flume::Sender<Sent>);

    impl Link for RenamePeer {
        fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<Pending<Vec<u8>>> {
            let deadline = request.deadline.unwrap();
            let (reply, rx) = flume::bounded(1);
            self.0.send(Sent { thread: std::thread::current().id(), request, reply }).unwrap();
            Ok(Pending::new(deadline, Box::pin(async move { rx.recv_async().await.map_err(|_| Error::Disconnected)? })))
        }

        fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
            panic!("unexpected subscription")
        }
    }

    fn connect(runtime: &tokio::runtime::Handle, sent: flume::Sender<Sent>) -> Connection {
        Connection::application(
            ClientToHub::client(RenamePeer(sent)),
            None,
            stand_in_hub::Device,
            runtime.clone(),
            |_| Box::pin(std::future::ready(())),
        )
        .unwrap()
        .0
    }

    #[test]
    fn unwaited_quit_commands_match_protocol_and_keep_workspace_rename() {
        let spec = ClientToHub::spec();
        for method in UNWAITED_ON_QUIT {
            assert!(spec.method(method).is_ok(), "unknown method {method}");
        }
        assert!(!UNWAITED_ON_QUIT.contains(&"Workspaces.rename"));
    }

    #[test]
    fn workspace_rename_admits_before_returning_and_preserves_errors_and_deadline() {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (tx, rx) = flume::unbounded();
        let first = connect(runtime.handle(), tx);
        let hub = Hub::caught_up_on(&first);
        let caller = std::thread::current().id();
        let id = WorkspaceId::from("ws");

        let before = Instant::now();
        let reply = hub.rename_workspace(id.clone(), "First".into());
        let after = Instant::now();
        let sent = rx.try_recv().expect("rename must be admitted before rename_workspace returns");
        assert_eq!(sent.thread, caller, "admission must run synchronously on the caller thread");
        assert_eq!(sent.request.method.name, "Workspaces.rename");
        assert!(sent.request.order.is_none());
        let deadline = sent.request.deadline.unwrap();
        assert!((before + RPC_TIMEOUT..=after + RPC_TIMEOUT).contains(&deadline));
        assert!(hub.commands().finished().try_recv().is_ok(), "rRPC rename must not use the legacy command counter");
        sent.reply.send(Ok(rrpc::encode(RenameOutcome::Renamed).unwrap())).unwrap();
        reply.wait().unwrap();

        let outcomes = [
            (RenameOutcome::Missing, ErrorCode::NotFound),
            (RenameOutcome::EmptyTitle, ErrorCode::InvalidRequest),
            (RenameOutcome::TitleTooLong { maximum: 80 }, ErrorCode::InvalidRequest),
        ];
        for (index, (outcome, code)) in outcomes.into_iter().enumerate() {
            let reply = hub.rename_workspace(id.clone(), format!("Name {index}"));
            let sent = rx.try_recv().unwrap();
            sent.reply.send(Ok(rrpc::encode(outcome).unwrap())).unwrap();
            assert!(matches!(reply.wait(), Err(ClientError::Api(error)) if error.code == code));
        }

        let malformed = hub.rename_workspace(id.clone(), "Malformed".into());
        rx.try_recv().unwrap().reply.send(Err(Error::Malformed)).unwrap();
        assert!(matches!(malformed.wait(), Err(ClientError::Api(error)) if error.code == ErrorCode::Internal));

        // Disconnect and reconnect never replay; a late answer from round 1 still delivers without sending on round 2.
        let late = hub.rename_workspace(id, "Late".into());
        let first_sent = rx.try_recv().unwrap();
        let (next_tx, next_rx) = flume::unbounded();
        let next = connect(runtime.handle(), next_tx);
        hub.carry_on_to(&next);
        assert!(next_rx.try_recv().is_err(), "reconnect must never replay a rename");
        first_sent.reply.send(Ok(rrpc::encode(RenameOutcome::Renamed).unwrap())).unwrap();
        late.wait().unwrap();
        assert!(next_rx.try_recv().is_err());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn dropping_a_pending_rename_reply_still_records_attempt_timing_and_timeout() {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (tx, rx) = flume::unbounded();
        let connection = connect(runtime.handle(), tx);
        let hub = Hub::caught_up_on(&connection);
        let requests = hub.watch_requests();

        let before = Instant::now();
        let reply = hub.rename_workspace(WorkspaceId::from("ws"), "Slow".into());
        let admitted = Instant::now();
        let sent = rx.try_recv().unwrap();
        drop(reply);
        assert_eq!(requests.pending().count, 1);
        assert!(requests.completed().is_empty());

        let answered = Instant::now();
        sent.reply.send(Err(Error::Timeout)).unwrap();
        waiting::thread::until(Duration::from_secs(5), "dropped rename timeout diagnostic", || {
            !requests.completed().is_empty()
        });
        let completed = requests.completed();
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].name, "WorkspaceRename");
        assert!(completed[0].timeout);
        assert_eq!(requests.pending().count, 0);
        assert!(completed[0].end >= answered);
        let started = completed[0].end.checked_sub(completed[0].elapsed).unwrap();
        assert!((before..=admitted).contains(&started));
    }
}
