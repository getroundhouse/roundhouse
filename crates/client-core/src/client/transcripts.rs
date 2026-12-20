//! Search results can be previewed again after reconnecting on the same protocol.

use std::time::Instant;

use protocol::client::log::{Exchange, TranscriptGroup, TranscriptPreview, TranscriptSearch};
use protocol::client::transcripts::{
    PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome, Spelling, TranscriptsClient,
};
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::find::NeedleError;
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};
use protocol::model::WorkspaceId;
use rrpc::Error;

use crate::{ClientError, Hub, Reply};

#[derive(Debug)]
pub struct Matches {
    pub query: TranscriptQuery,
    search: Search,
    groups: Vec<TranscriptGroup>,
    answered: Answered,
}

#[derive(Clone, Copy, Debug)]
enum Answered {
    Seven(Spelling),
    // Goes at client protocol 7. Six names its spelling rules as text and can only be previewed on six.
    Six(TranscriptMode),
}

#[derive(Debug, Default)]
pub struct Previewed {
    /// `None` when the workspace has no match at that offset.
    pub exchange: Option<Exchange>,
    // Goes at client protocol 7. Six doesn't count again.
    count: Option<(WorkspaceId, u64)>,
}

impl Hub {
    pub fn search_transcripts(&self, search: Search) -> Reply<Matches> {
        // A search that waits its turn to be sent has that much less time at the hub.
        let deadline = Instant::now() + SEARCH_TIMEOUT;
        self.start_read(move |connection| {
            let (answered, groups) = if let Some(client) = connection.application_client() {
                let client = TranscriptsClient::new(client.clone().until(deadline));
                match client.search(search.clone()).enqueue()?.wait()? {
                    SearchOutcome::Invalid(error) => return Err(invalid(error)),
                    SearchOutcome::Found { groups, .. } if groups.iter().any(|g| g.count == 0) => {
                        return Err(Error::Malformed.into());
                    }
                    SearchOutcome::Found { mode, groups } => (Answered::Seven(mode), groups),
                }
            } else {
                // Goes at client protocol 7. Only six needs the JSON request.
                let ask = TranscriptSearch { query: search.query.clone(), scope: Some(search.scope.clone()) };
                let found = connection.call(ask)?;
                (Answered::Six(found.mode), found.groups)
            };
            let mode = match answered {
                Answered::Seven(mode) => TranscriptMode::from(mode),
                Answered::Six(mode) => mode,
            };
            let query = mode.parse(&search.query).map_err(invalid)?;
            Ok(Matches { query, search, groups, answered })
        })
    }
}

impl Matches {
    pub fn group(&self, index: usize) -> Option<&TranscriptGroup> {
        self.groups.get(index)
    }

    pub fn groups(&self) -> impl Iterator<Item = &TranscriptGroup> {
        self.groups.iter()
    }

    pub fn retain(&mut self, keep: impl FnMut(&TranscriptGroup) -> bool) {
        self.groups.retain(keep);
    }

    // Goes at client protocol 7. Older hubs leave filtering and ordering to the caller.
    pub fn literal_groups(&mut self) -> Option<&mut Vec<TranscriptGroup>> {
        matches!(self.answered, Answered::Six(TranscriptMode::Literal)).then_some(&mut self.groups)
    }

    /// The hub counts the workspace's matches again for each preview, up to the newest the search found, so stepping
    /// wraps where they end now.
    pub fn count_as(&mut self, shown: &Previewed) {
        if let Some((workspace, count)) = &shown.count
            && let Some(group) = self.groups.iter_mut().find(|g| &g.workspace == workspace)
        {
            group.count = *count;
        }
    }

    pub fn preview(&self, hub: &Hub, index: usize, offset: u64) -> Reply<Previewed> {
        let Some(group) = self.groups.get(index).cloned() else { return Reply::now(Ok(Previewed::default())) };
        let search = self.search.clone();
        match self.answered {
            Answered::Seven(mode) => {
                let deadline = Instant::now() + RPC_TIMEOUT;
                hub.start_read(move |connection| {
                    let client = connection.application_client().ok_or(ClientError::Disconnected)?;
                    let TranscriptGroup { workspace, newest_ms, .. } = group;
                    let call = TranscriptsClient::new(client.clone()).preview(
                        search,
                        mode,
                        workspace.clone(),
                        newest_ms,
                        offset,
                    );
                    let (exchange, count) = match call.until(deadline).enqueue()?.wait()? {
                        PreviewOutcome::Found { exchange, count } => (Some(exchange), count),
                        PreviewOutcome::OutOfRange { count } => (None, count),
                        PreviewOutcome::Invalid(error) => return Err(invalid(error)),
                    };
                    if exchange.is_some() != (offset < count) {
                        return Err(Error::Malformed.into());
                    }
                    Ok(Previewed { exchange, count: Some((workspace, count)) })
                })
            }
            Answered::Six(mode) => {
                let ask = TranscriptPreview {
                    query: search.query,
                    mode,
                    workspace: group.workspace,
                    newest_ms: group.newest_ms,
                    offset,
                };
                hub.start_read(move |connection| {
                    if connection.application_client().is_some() {
                        return Err(ClientError::Disconnected);
                    }
                    Ok(Previewed { exchange: connection.call(ask)?.exchange, count: None })
                })
            }
        }
    }
}

fn invalid(error: NeedleError) -> ClientError {
    ApiError::new(ErrorCode::InvalidRequest, error.to_string()).into()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;
    use protocol::model::{Place, Seq};

    use super::*;
    use crate::Connection;
    use crate::client::queries::{Peer, Query, control_pipe};

    fn open(send: &flume::Sender<Query>) -> (Connection, flume::Receiver<ClientRequest>) {
        let (connection, legacy) = control_pipe("phone");
        let client = ClientToHub::client(Peer(send.clone()));
        connection.use_client_seven(client, |_| panic!("unexpected read")).unwrap();
        (connection, legacy)
    }

    fn legacy_search(request: &ClientRequest) -> bool {
        matches!(request, ClientRequest::TranscriptSearch(_) | ClientRequest::TranscriptPreview(_))
    }

    fn group(name: &str, count: u64) -> TranscriptGroup {
        TranscriptGroup { workspace: name.into(), count, newest_ms: 8 }
    }

    fn exchange(chat: &str) -> Exchange {
        Exchange {
            chat: chat.into(),
            seq: Seq::FIRST,
            place: Place::FIRST,
            at_ms: 8,
            prompt: Some("plan".into()),
            from_agent: false,
            reply: None,
            matched_reply: false,
        }
    }

    #[test]
    fn one_reply_lists_every_workspace_and_each_preview_counts_its_workspace_again() {
        let (send, requests) = flume::unbounded();
        let (first, legacy) = open(&send);
        let hub = Hub::caught_up_on(&first);
        let next = || requests.recv_timeout(Duration::from_secs(5)).unwrap();
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let mode = Spelling::AsTyped;
        let start = Instant::now();
        let result = hub.search_transcripts(search.clone());
        let submitted = Instant::now();
        let Query { request, respond } = next();
        assert_eq!(request.method.name, "Transcripts.search");
        assert_eq!(request.input, rrpc::encode((&search,)).unwrap());
        assert!((start + SEARCH_TIMEOUT..=submitted + SEARCH_TIMEOUT).contains(&request.deadline.unwrap()));
        let found = SearchOutcome::Found { mode, groups: vec![group("oak", 2), group("elm", 3)] };
        respond.send(rrpc::encode(found)).unwrap();
        let mut found = result.wait().unwrap();
        assert_eq!(found.groups().count(), 2);

        let preview = found.preview(&hub, 1, 2);
        let Query { request, respond } = next();
        assert_eq!(request.method.name, "Transcripts.preview");
        let elm = WorkspaceId::from("elm");
        assert_eq!(request.input, rrpc::encode((&search, mode, &elm, 8_i64, 2_u64)).unwrap());
        respond.send(rrpc::encode(PreviewOutcome::OutOfRange { count: 2 })).unwrap();
        let shown = preview.wait().unwrap();
        assert_eq!(shown.exchange, None);
        found.count_as(&shown);
        assert_eq!(found.groups().map(|g| g.count).collect::<Vec<_>>(), [2, 2]);
        found.retain(|g| g.workspace != elm);
        found.count_as(&shown);
        assert_eq!(found.groups().map(|g| g.count).collect::<Vec<_>>(), [2]);

        let preview = found.preview(&hub, 0, 1);
        next().respond.send(rrpc::encode(PreviewOutcome::Found { exchange: exchange("new"), count: 5 })).unwrap();
        let shown = preview.wait().unwrap();
        assert_eq!(shown.exchange, Some(exchange("new")));
        found.count_as(&shown);
        assert_eq!(found.group(0).unwrap().count, 5);
        assert_eq!(found.preview(&hub, 1, 0).wait().unwrap().exchange, None);
        for (offset, wrong) in [
            (1, PreviewOutcome::Found { exchange: exchange("past"), count: 1 }),
            (1, PreviewOutcome::OutOfRange { count: 2 }),
        ] {
            let preview = found.preview(&hub, 0, offset);
            next().respond.send(rrpc::encode(wrong)).unwrap();
            assert!(matches!(preview.wait(), Err(ClientError::Api(e)) if e.code == ErrorCode::Internal));
        }
        assert!(requests.is_empty());
        assert!(!legacy.try_iter().any(|r| legacy_search(&r)));
    }

    #[test]
    fn a_late_preview_cannot_open_on_the_next_connection() {
        let (send, requests) = flume::unbounded();
        let (first, legacy) = open(&send);
        let hub = Hub::caught_up_on(&first);
        let next = || requests.recv_timeout(Duration::from_secs(5)).unwrap();
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let result = hub.search_transcripts(search);
        let found = SearchOutcome::Found { mode: Spelling::AsTyped, groups: vec![group("oak", 1)] };
        next().respond.send(rrpc::encode(found)).unwrap();
        let found = result.wait().unwrap();

        let preview = found.preview(&hub, 0, 0);
        let Query { request, respond } = next();
        let (second, control) = open(&send);
        hub.carry_on_to(&second);
        let answer = rrpc::encode(PreviewOutcome::Found { exchange: exchange("old"), count: 1 }).unwrap();
        respond.send(Ok(answer.clone())).unwrap();
        assert!(matches!(preview.wait(), Err(ClientError::Disconnected)));
        let fresh = found.preview(&hub, 0, 0);
        let again = next();
        assert_eq!(again.request.input, request.input);
        again.respond.send(rrpc::encode(PreviewOutcome::OutOfRange { count: 0 })).unwrap();
        assert_eq!(fresh.wait().unwrap().exchange, None);

        let closing = found.preview(&hub, 0, 0);
        let pending = next();
        second.disconnect();
        pending.respond.send(Ok(answer)).unwrap();
        assert!(matches!(closing.wait(), Err(ClientError::Disconnected)));

        let (six, asked) = control_pipe("phone");
        hub.carry_on_to(&six);
        assert!(matches!(found.preview(&hub, 0, 0).wait(), Err(ClientError::Disconnected)));
        assert!(!asked.try_iter().any(|r| legacy_search(&r)));
        assert!(requests.is_empty());
        assert!(!legacy.try_iter().chain(control.try_iter()).any(|r| legacy_search(&r)));
    }

    #[test]
    fn failed_queries_never_try_the_control_pipe_or_publish_partial_results() {
        let (send, requests) = flume::unbounded();
        let (first, legacy) = open(&send);
        let hub = Hub::caught_up_on(&first);
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let next = || requests.recv_timeout(Duration::from_secs(5)).unwrap().respond;
        let denied = hub.search_transcripts(search.clone());
        next().send(Err(Error::Unauthorized)).unwrap();
        assert!(denied.wait().unwrap_err().is_unauthorized());

        let mode = Spelling::AsTyped;
        let list = |count| rrpc::encode(SearchOutcome::Found { mode, groups: vec![group("oak", count)] });
        for (refused, code) in [(Err(Error::Unavailable), ErrorCode::Unavailable), (list(0), ErrorCode::Internal)] {
            let incomplete = hub.search_transcripts(search.clone());
            next().send(refused).unwrap();
            assert!(matches!(incomplete.wait(), Err(ClientError::Api(e)) if e.code == code));
        }

        let complete = hub.search_transcripts(search.clone());
        next().send(list(1)).unwrap();
        let found = complete.wait().unwrap();
        let failure = |error| {
            let preview = found.preview(&hub, 0, 0);
            next().send(Err(error)).unwrap();
            preview.wait().unwrap_err()
        };
        assert!(failure(Error::Unauthorized).is_unauthorized());
        assert!(failure(Error::Unsupported).is_unsupported());
        assert!(matches!(failure(Error::Timeout), ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut));
        let slow = hub.search_transcripts(search);
        let reply = next();
        reply.send(list(1)).unwrap();
        let (second, _) = open(&send);
        hub.carry_on_to(&second);
        assert!(matches!(slow.wait(), Err(ClientError::Disconnected)));
        assert!(requests.is_empty());
        assert!(!legacy.try_iter().any(|r| legacy_search(&r)));
    }
}
