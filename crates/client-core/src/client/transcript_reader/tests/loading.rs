use std::path::Path;

use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, subscriptions};

use crate::stand_in_hub::{Does, StandIn};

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
