use rrpc::{Call, Client, Error, Kind, Message, Pending, Result};

use super::Connection;
use crate::{Hub, Round};

impl Connection {
    /// Sends one rRPC call before returning, within the timeout its method declares. Dropping the reply cancels a
    /// query. A command still finishes, and Quit waits for it.
    pub fn send<C, T, O>(&self, call: impl FnOnce(C) -> Call<T, O>) -> Pending<T, O>
    where
        C: From<Client>,
        T: Message,
        O: 'static,
    {
        self.admit(call).unwrap_or_else(Pending::failed)
    }

    fn admit<C, T, O>(&self, call: impl FnOnce(C) -> Call<T, O>) -> Result<Pending<T, O>>
    where
        C: From<Client>,
        T: Message,
        O: 'static,
    {
        let call = call(C::from(self.ready_application()?.client.clone()));
        let attempt = self.lasting().recorder.sent(call.method()?.name);
        Ok(call.enqueue()?.map(|answer| {
            if let Some(attempt) = attempt {
                attempt.answered(&answer);
            }
            answer
        }))
    }
}

impl Hub {
    /// Sends as [`Connection::send`] does, once the connection has caught up. Before then, it fails with
    /// [`Error::Disconnected`]. So does a query whose answer is taken after a reconnect, since it may be out of date.
    pub fn send<C, T, O>(&self, call: impl FnOnce(C) -> Call<T, O>) -> Pending<T, O>
    where
        C: From<Client>,
        T: Message,
        O: 'static,
    {
        let (round, connection) = self.connection_round();
        self.send_over(round, connection, call)
    }

    /// Sends as [`Self::send`] does, but only on the connection of `round`. What someone chose from what one connection
    /// showed them is never sent on its replacement.
    pub fn send_on<C, T, O>(&self, round: Round, call: impl FnOnce(C) -> Call<T, O>) -> Pending<T, O>
    where
        C: From<Client>,
        T: Message,
        O: 'static,
    {
        let (now, connection) = self.connection_round();
        self.send_over(now, connection.filter(|_| now == round), call)
    }

    fn send_over<C, T, O>(
        &self,
        round: Round,
        connection: Option<Connection>,
        call: impl FnOnce(C) -> Call<T, O>,
    ) -> Pending<T, O>
    where
        C: From<Client>,
        T: Message,
        O: 'static,
    {
        let Some(connection) = connection else { return Pending::failed(Error::Disconnected) };
        let mut query = false;
        let reply = connection.send(|client| {
            let call = call(client);
            query = call.method().is_ok_and(|method| method.kind == Kind::Query);
            call
        });
        if !query {
            return reply;
        }
        let hub = self.clone();
        reply.map(move |answer| {
            let revoked = matches!(answer, Err(Error::Unauthorized));
            if hub.has_left(round, revoked) { Err(Error::Disconnected) } else { answer }
        })
    }

    /// Whether the connection that caught up in `round` has gone. A revocation can close it before its error is
    /// delivered, so that error still counts.
    pub(super) fn has_left(&self, round: Round, revoked: bool) -> bool {
        let (now, connection) = self.connection_round();
        now != round || (!revoked && connection.is_none_or(|connection| connection.is_disconnected()))
    }
}

#[cfg(test)]
mod tests {
    use std::thread::ThreadId;

    use protocol::client::ClientRequest;
    use protocol::client::accounts::{AgentAccountsClient, Choice};
    use protocol::client::github_accounts::GithubLoginsClient;
    use protocol::client::titles::{RenameOutcome, WorkspacesClient};
    use protocol::client::v7::ClientToHub;
    use protocol::client::workspaces::WorkspaceRename;
    use protocol::model::{AgentKind, GhLogin};
    use rrpc::{Command, Link, Query, Request, Task};
    use tokio::sync::{mpsc, oneshot};

    use super::*;
    use crate::client::application::UNWAITED_ON_QUIT;
    use crate::client::queries::control_pipe;
    use crate::stand_in_hub;

    struct Heard {
        thread: ThreadId,
        request: Request,
        reply: oneshot::Sender<Result<Vec<u8>>>,
    }

    struct Hears(mpsc::UnboundedSender<Heard>);

    impl Link for Hears {
        fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>> {
            let deadline = std::time::Instant::now() + request.method.timeout.unwrap();
            let (reply, answer) = oneshot::channel();
            self.0.send(Heard { thread: std::thread::current().id(), request, reply }).unwrap();
            Ok(Pending::new(deadline, Box::pin(async move { answer.await.map_err(|_| Error::Disconnected)? })))
        }

        fn exchange(&self, _: Request) -> Task<'_, rrpc::Opening> {
            panic!("unexpected subscription")
        }
    }

    fn connect() -> (Connection, mpsc::UnboundedReceiver<Heard>) {
        let (send, heard) = mpsc::unbounded_channel();
        (stand_in_hub::sending_to(ClientToHub::client(Hears(send))), heard)
    }

    fn rename() -> impl FnOnce(WorkspacesClient) -> Command<RenameOutcome> {
        |api| api.rename(WorkspaceRename { id: "ws".into(), title: "Alpha".into() })
    }

    fn gh_login() -> impl FnOnce(GithubLoginsClient) -> Query<GhLogin> {
        |api| api.gh_login()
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
    fn a_call_is_sent_before_send_returns_and_gives_back_the_hubs_answer() {
        let (connection, mut heard) = connect();
        let hub = Hub::caught_up_on(&connection);

        for answer in [Ok(RenameOutcome::Renamed), Ok(RenameOutcome::Missing), Err(Error::Timeout)] {
            let reply = hub.send(rename());
            let sent = heard.try_recv().expect("sent before `send` returned");
            assert_eq!(sent.thread, std::thread::current().id());
            assert_eq!(sent.request.method.name, "Workspaces.rename");
            sent.reply.send(answer.clone().and_then(rrpc::encode)).unwrap();
            assert_eq!(reply.wait(), answer);
        }
        assert!(heard.is_empty());
    }

    #[test]
    fn after_a_reconnect_a_command_keeps_its_answer_a_query_loses_it_and_neither_is_sent_again() {
        let (first, mut heard) = connect();
        let hub = Hub::caught_up_on(&first);
        let (renaming, reading) = (hub.send(rename()), hub.send(gh_login()));
        let [rename, read] = [heard.try_recv().unwrap(), heard.try_recv().unwrap()];
        rename.reply.send(rrpc::encode(RenameOutcome::Renamed)).unwrap();
        read.reply.send(rrpc::encode(GhLogin::LoggedOut)).unwrap();

        let (next, heard_next) = connect();
        hub.carry_on_to(&next);

        assert_eq!(renaming.wait(), Ok(RenameOutcome::Renamed));
        assert_eq!(reading.wait(), Err(Error::Disconnected));
        assert!(heard.is_empty() && heard_next.is_empty());
    }

    #[test]
    fn a_call_for_one_connection_is_never_sent_on_the_next() {
        let (first, mut heard) = connect();
        let hub = Hub::caught_up_on(&first);
        let round = hub.round();
        drop(hub.send_on(round, rename()));
        assert_eq!(heard.try_recv().unwrap().request.method.name, "Workspaces.rename");

        let (next, heard_next) = connect();
        hub.carry_on_to(&next);

        assert_eq!(hub.send_on(round, rename()).wait(), Err(Error::Disconnected));
        assert!(heard.is_empty() && heard_next.is_empty());
    }

    #[test]
    fn a_query_refused_as_the_connection_closes_says_so_and_any_other_answer_is_lost() {
        for (answer, taken) in
            [(Err(Error::Unauthorized), Error::Unauthorized), (Ok(GhLogin::LoggedOut), Error::Disconnected)]
        {
            let (connection, mut heard) = connect();
            let hub = Hub::caught_up_on(&connection);
            let reading = hub.send(gh_login());
            heard.try_recv().unwrap().reply.send(answer.and_then(rrpc::encode)).unwrap();

            connection.application_ended()(Error::Unauthorized);

            assert_eq!(reading.wait(), Err(taken));
        }
    }

    #[test]
    fn only_an_answered_call_counts_in_the_request_timings() {
        let (connection, mut heard) = connect();
        let hub = Hub::caught_up_on(&connection);
        let requests = hub.watch_requests();

        let dropped = hub.send(gh_login());
        heard.try_recv().unwrap();
        assert_eq!(requests.pending().count, 1);
        drop(dropped);
        assert_eq!(requests.pending().count, 0);
        assert!(requests.completed().is_empty());

        let slow = hub.send(rename());
        heard.try_recv().unwrap().reply.send(Err(Error::Timeout)).unwrap();
        assert_eq!(slow.wait(), Err(Error::Timeout));
        let completed = requests.completed();
        assert_eq!(
            completed.iter().map(|call| (call.name, call.timeout)).collect::<Vec<_>>(),
            [("Workspaces.rename", true)]
        );
    }

    #[test]
    fn a_hub_without_the_method_is_unsupported_and_nothing_goes_over_the_control_connection() {
        let (connection, control) = control_pipe("phone");
        let choose = |api: AgentAccountsClient| api.set_default(AgentKind::Claude, Choice::Automatic);
        assert_eq!(connection.send(choose).wait().unwrap_err(), Error::Unsupported);

        let (send, heard) = mpsc::unbounded_channel();
        let mut spec = ClientToHub::spec();
        spec.methods.retain(|method| !method.name.starts_with("AgentAccounts."));
        connection.use_client_seven(Client::new(spec, Hears(send)), |_| panic!("unexpected read")).unwrap();
        assert_eq!(connection.send(choose).wait().unwrap_err(), Error::Unsupported);

        assert!(heard.is_empty());
        assert!(control.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));
    }
}
