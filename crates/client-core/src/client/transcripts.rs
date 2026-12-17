//! Search results can be previewed again after reconnecting on the same protocol.

use std::time::Instant;

use protocol::client::log::{Exchange, TranscriptGroup, TranscriptGroups, TranscriptPreview, TranscriptSearch};
use protocol::client::transcripts::{
    Group, PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome, Spelling, TranscriptsClient,
};
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::find::NeedleError;
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};
use rrpc::Error;

use crate::{ClientError, Hub, Reply, Result};

#[derive(Debug)]
pub struct Matches {
    pub query: TranscriptQuery,
    search: Search,
    groups: Groups,
}

#[derive(Debug)]
enum Groups {
    Seven { mode: Spelling, groups: Vec<Group> },
    // Goes at client protocol 7. Six has no group references.
    Six(TranscriptGroups),
}

impl Hub {
    pub fn search_transcripts(&self, search: Search) -> Reply<Matches> {
        let deadline = Instant::now() + SEARCH_TIMEOUT;
        self.start_read(move |connection| {
            let groups = if let Some(client) = connection.application_client() {
                let client = TranscriptsClient::new(client.clone().until(deadline));
                all_groups(&client, &search)?
            } else {
                // Goes at client protocol 7. Only six needs the JSON request.
                let ask = TranscriptSearch { query: search.query.clone(), scope: Some(search.scope.clone()) };
                Groups::Six(connection.call(ask)?)
            };
            let mode = match &groups {
                Groups::Seven { mode, .. } => TranscriptMode::from(*mode),
                Groups::Six(found) => found.mode,
            };
            let query = mode.parse(&search.query).map_err(invalid)?;
            Ok(Matches { query, search, groups })
        })
    }
}

impl Matches {
    pub fn group(&self, index: usize) -> Option<&TranscriptGroup> {
        match &self.groups {
            Groups::Seven { groups, .. } => groups.get(index).map(|group| &group.summary),
            Groups::Six(found) => found.groups.get(index),
        }
    }

    pub fn groups(&self) -> impl Iterator<Item = &TranscriptGroup> {
        (0..).map_while(|i| self.group(i))
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&TranscriptGroup) -> bool) {
        match &mut self.groups {
            Groups::Seven { groups, .. } => groups.retain(|group| keep(&group.summary)),
            Groups::Six(found) => found.groups.retain(keep),
        }
    }

    // Goes at client protocol 7. Older hubs leave filtering and ordering to the caller.
    pub fn literal_groups(&mut self) -> Option<&mut Vec<TranscriptGroup>> {
        let Groups::Six(found) = &mut self.groups else { return None };
        (found.mode == TranscriptMode::Literal).then_some(&mut found.groups)
    }

    pub fn preview(&self, hub: &Hub, index: usize, offset: u64) -> Reply<Option<Exchange>> {
        match &self.groups {
            Groups::Seven { groups, mode } => {
                let Some(group) = groups.get(index).cloned() else { return Reply::now(Ok(None)) };
                let (mode, search) = (*mode, self.search.clone());
                let deadline = Instant::now() + RPC_TIMEOUT;
                hub.start_read(move |connection| {
                    let client = connection.application_client().ok_or(ClientError::Disconnected)?;
                    let call = TranscriptsClient::new(client.clone()).preview(search, mode, group, offset);
                    match call.until(deadline).enqueue()?.wait()? {
                        PreviewOutcome::Found(exchange) => Ok(Some(exchange)),
                        PreviewOutcome::MatchesExpired | PreviewOutcome::OutOfRange => Ok(None),
                        PreviewOutcome::Invalid(error) => Err(invalid(error)),
                    }
                })
            }
            // Goes at client protocol 7. A six result can only be previewed on six.
            Groups::Six(found) => {
                let Some(group) = found.groups.get(index) else { return Reply::now(Ok(None)) };
                let ask = TranscriptPreview {
                    query: self.search.query.clone(),
                    mode: found.mode,
                    workspace: group.workspace.clone(),
                    newest_ms: group.newest_ms,
                    offset,
                };
                hub.start_read(move |connection| {
                    if connection.application_client().is_some() {
                        return Err(ClientError::Disconnected);
                    }
                    Ok(connection.call(ask)?.exchange)
                })
            }
        }
    }
}

fn all_groups(client: &TranscriptsClient, search: &Search) -> Result<Groups> {
    let mut cursor = None;
    let mut groups = Vec::new();
    let mut spelling = None;
    // Bound a peer that keeps sending well-formed pages without ever finishing.
    let mut remaining = 32_usize << 20;
    loop {
        match client.search(search.clone(), cursor).enqueue()?.wait()? {
            SearchOutcome::Invalid(error) => return Err(invalid(error)),
            SearchOutcome::CursorExpired => return Err(Error::Expired.into()),
            SearchOutcome::Found { mode, groups: page, next } => {
                if spelling.replace(mode).is_some_and(|old| old != mode)
                    || page.iter().any(|g| g.summary.count == 0)
                    || page.is_empty() && (cursor.is_some() || next.is_some())
                {
                    return Err(Error::Malformed.into());
                }
                for group in page {
                    let cost = size_of::<Group>() + group.summary.workspace.as_str().len();
                    remaining = remaining.checked_sub(cost).ok_or(Error::TooLarge)?;
                    groups.push(group);
                }
                let Some(next) = next else { return Ok(Groups::Seven { mode, groups }) };
                if usize::try_from(next.start) != Ok(groups.len())
                    || cursor.is_some_and(|c| c.boundary != next.boundary)
                {
                    return Err(Error::Malformed.into());
                }
                cursor = Some(next);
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
    use protocol::client::transcripts::{Boundary, Cursor, MatchRef};
    use protocol::client::v7::ClientToHub;
    use protocol::model::{Place, Seq};

    use super::*;
    use crate::Connection;
    use crate::client::queries::{Peer, Query};
    use crate::stand_in_hub::{Does, StandIn, refusing_every_start};

    fn open(send: &flume::Sender<Query>) -> (Connection, flume::Receiver<ClientRequest>) {
        let (connection, legacy) = StandIn::default()
            .dialed_as("phone")
            .connect_pipe("test", |r| {
                Does::Answers(Box::new(refusing_every_start(&r, ErrorCode::Unsupported, "no control reads")))
            })
            .unwrap();
        let client = ClientToHub::client(Peer(send.clone()));
        connection.use_client_seven(client, |_| panic!("unexpected read")).unwrap();
        (connection, legacy)
    }

    fn legacy_search(request: &ClientRequest) -> bool {
        matches!(request, ClientRequest::TranscriptSearch(_) | ClientRequest::TranscriptPreview(_))
    }

    fn group(name: &str) -> Group {
        let summary = TranscriptGroup { workspace: name.into(), count: 1, newest_ms: 8 };
        Group { summary, matches: MatchRef([3; 32]) }
    }

    #[test]
    fn all_pages_share_one_deadline_and_a_late_preview_cannot_open_on_the_next_connection() {
        let (send, requests) = flume::unbounded();
        let (first, legacy) = open(&send);
        let hub = Hub::caught_up_on(&first);
        let next = || requests.recv_timeout(Duration::from_secs(5)).unwrap();
        let search = Search { query: "plan".into(), scope: protocol::client::log::TranscriptScope::default() };
        let mode = Spelling::AsTyped;
        let cursor = Cursor { start: 1, boundary: Boundary([5; 32]) };
        let start = Instant::now();
        let result = hub.search_transcripts(search.clone());
        let submitted = Instant::now();
        let mut deadline = None;
        for (before, workspace, after) in [(None, "oak", Some(cursor)), (Some(cursor), "elm", None)] {
            let Query { request, respond } = next();
            assert_eq!(request.method.name, "Transcripts.search");
            assert_eq!(request.input, rrpc::encode((&search, before)).unwrap());
            let end = request.deadline.unwrap();
            assert!((start + SEARCH_TIMEOUT..=submitted + SEARCH_TIMEOUT).contains(&end));
            assert_eq!(*deadline.get_or_insert(end), end);
            let found = SearchOutcome::Found { mode, groups: vec![group(workspace)], next: after };
            respond.send(rrpc::encode(rrpc::Reply::new(found))).unwrap();
        }
        let found = result.wait().unwrap();
        assert_eq!(found.groups().count(), 2);

        let preview = found.preview(&hub, 1, 0);
        let Query { request, respond } = next();
        assert_eq!(request.method.name, "Transcripts.preview");
        assert_eq!(request.input, rrpc::encode((&search, mode, group("elm"), 0_u64)).unwrap());
        let (second, control) = open(&send);
        hub.carry_on_to(&second);
        let stale = PreviewOutcome::Found(Exchange {
            chat: "old".into(),
            seq: Seq::FIRST,
            place: Place::FIRST,
            at_ms: 8,
            prompt: Some("plan".into()),
            from_agent: false,
            reply: None,
            matched_reply: false,
        });
        respond.send(rrpc::encode(rrpc::Reply::new(stale))).unwrap();
        assert!(matches!(preview.wait(), Err(ClientError::Disconnected)));
        let fresh = found.preview(&hub, 1, 0);
        let again = next();
        assert_eq!(again.request.input, request.input);
        again.respond.send(rrpc::encode(rrpc::Reply::new(PreviewOutcome::MatchesExpired))).unwrap();
        assert_eq!(fresh.wait().unwrap(), None);

        let (six, asked) = crate::stand_in_hub::pipe(|_| Does::HangsUp);
        hub.carry_on_to(&six);
        assert!(matches!(found.preview(&hub, 1, 0).wait(), Err(ClientError::Disconnected)));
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
        let page = |after| {
            rrpc::encode(rrpc::Reply::new(SearchOutcome::Found { mode, groups: vec![group("oak")], next: after }))
        };
        let incomplete = hub.search_transcripts(search.clone());
        next().send(page(Some(Cursor { start: 1, boundary: Boundary([4; 32]) }))).unwrap();
        next().send(rrpc::encode(rrpc::Reply::new(SearchOutcome::CursorExpired))).unwrap();
        assert!(matches!(incomplete.wait(), Err(ClientError::Api(e)) if e.code == ErrorCode::Unavailable));

        let complete = hub.search_transcripts(search.clone());
        next().send(page(None)).unwrap();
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
        reply.send(page(None)).unwrap();
        hub.commands().finished().recv_timeout(Duration::from_secs(5)).unwrap();
        let (second, _) = open(&send);
        hub.carry_on_to(&second);
        assert!(matches!(slow.wait(), Err(ClientError::Disconnected)));
        assert!(requests.is_empty());
        assert!(!legacy.try_iter().any(|r| legacy_search(&r)));
    }
}
