use std::path::Path;

use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, subscriptions};
use protocol::model::{Seq, Session};

use crate::stand_in_hub::{Does, StandIn};

/// The pending approval lies well before the initial window.
pub(in super::super) const LAST_SEQ: Seq = Seq::new(1800);

/// Answers each request but its hello as `answer` says, on each connection, and none where it says `None`.
pub(in crate::client) fn start_hub_answering(
    socket: &Path,
    mut answer: impl FnMut(&ClientRequest) -> Option<ReplyOutcome> + Send + 'static,
) -> flume::Receiver<ClientRequest> {
    StandIn::of_build("scripted").to_every_connection().listen(socket, move |request| answers(answer(&request)))
}

pub(in crate::client) fn answers(outcome: Option<ReplyOutcome>) -> Does {
    outcome.map_or(Does::Nothing, |outcome| Does::Answers(Box::new(outcome)))
}

/// Nothing for letting go of a subscription, which is sent without waiting for a reply.
pub(in super::super) fn answered_simply(request: &ClientRequest) -> Option<ReplyOutcome> {
    if let ClientRequest::Subscribe(subscribe) = request {
        let subscribed = ClientResponse::Subscribed(subscriptions::Subscribed::default());
        (!subscribe.start.is_empty()).then_some(ReplyOutcome::Response(subscribed))
    } else {
        Some(ReplyOutcome::Response(ClientResponse::Ok))
    }
}

pub(in crate::client) fn follows_session(request: &ClientRequest) -> Option<subscriptions::LogFrom> {
    let ClientRequest::Subscribe(subscribe) = request else { return None };
    subscribe.start.iter().find_map(|start| {
        let subscriptions::Subject::Session { from, .. } = &start.subject else { return None };
        Some(from.clone().unwrap_or(subscriptions::LogFrom::Seq { seq: Seq::FIRST }))
    })
}

pub(in super::super) fn session() -> Session {
    Session { last_seq: LAST_SEQ, ..protocol::fixtures::session("s") }
}

pub(in crate::client) fn refused(code: ErrorCode, message: &str) -> ReplyOutcome {
    ReplyOutcome::Error(ApiError::new(code, message))
}

pub(in super::super) struct Idle;

impl rrpc::Incoming for Idle {
    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> rrpc::Task<'_, rrpc::Delivery> {
        Box::pin(std::future::pending())
    }
}
