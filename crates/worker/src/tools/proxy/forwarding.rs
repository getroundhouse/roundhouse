use http_body_util::Either;
use hyper::body::{Bytes, Incoming};
use hyper::header::{CONNECTION, HeaderMap, HeaderValue};
use hyper::{Method, Response, StatusCode};
use protocol::model::ToolServerId;
use protocol::worker::{AskForToolAccess, RenewToolServer, ToolAccess};
use tool_server_http::{Redirected, access_wanted};
use tracing::warn;

use super::message::Message;
use super::observing::Observing;
use super::passed_on::{Of, is_for_events};
use super::server::Server;
use super::under_way::TooMany;
use super::{Failure, PassedOn, Proxy, Target, failure, headers};
use crate::tools::http::AnswerBody;
use crate::tools::{Caller, HubCalls};

pub(in super::super) const METHODS: [Method; 3] = [Method::POST, Method::GET, Method::DELETE];

pub(in super::super) struct Asked<'a> {
    pub(in super::super) route: Option<uuid::Uuid>,
    pub(in super::super) method: &'a Method,
    pub(in super::super) headers: &'a HeaderMap,
    /// Whole, since it's one message, whose ID an error answers, and which a redirect has sent again.
    pub(in super::super) body: Bytes,
    pub(in super::super) caller: &'a Caller,
    pub(in super::super) hub: &'a HubCalls,
}

impl Asked<'_> {
    // A fresh call follows a move. A reply or continuation carries data meant only for the original server and account.
    fn can_follow_change(&self) -> bool {
        if self.method != Method::POST {
            return true;
        }
        let Ok(message) = serde_json::from_slice::<serde_json::Value>(&self.body) else { return false };
        message["method"].is_string()
            && message["params"].get("inputResponses").is_none()
            && message["params"].get("requestState").is_none()
    }
}

impl Proxy {
    pub(in super::super) async fn forward(&self, id: &ToolServerId, asked: Asked<'_>) -> Response<AnswerBody> {
        let Some(server) = self.server(id) else { return failure::not_set(&asked.body) };
        if asked.route != Some(server.route) && !asked.can_follow_change() {
            return Failure::Changed.answer(server.label.as_str(), &asked.body);
        }
        let counted = match self.under_way.counted(&server.id) {
            Ok(counted) => counted,
            Err(TooMany { first }) => return too_many(&server, &asked, first),
        };
        match self.answered(&server, &asked).await {
            Ok(response) => {
                // A stream of events stays open for as long as the agent is connected, so it counts only until it's
                // begun.
                let message = if *asked.method == Method::POST { Message::of(&asked.body) } else { None };
                let of = if is_for_events(asked.method, message.as_ref()) {
                    Of::Events(Some(Box::pin(self.gone(&server))))
                } else {
                    Of::Call { _counted: counted }
                };
                let observing = message.and_then(|message| Observing::for_request(&server, &asked, &response, message));
                passed_on(response, |body| PassedOn::new(body, of, observing))
            }
            Err(failure) => {
                warn!(name: "tool_server.request_failed", server_id = %server.id, ?failure, "A request to a tool server failed");
                failure.answer(server.label.as_str(), &asked.body)
            }
        }
    }

    async fn answered(&self, server: &Server, asked: &Asked<'_>) -> Result<Response<Incoming>, Failure> {
        let target = server.target.as_ref().map_err(|unusable| *unusable)?;
        let response = self.ask(target, asked).await?;
        if response.status() == StatusCode::UNAUTHORIZED
            && let Some(renewed) = renewed(server, target, asked).await?
        {
            let response = self.ask(&renewed, asked).await?;
            return unless_refused(server, &renewed, response, asked).await;
        }
        unless_refused(server, target, response, asked).await
    }

    async fn ask(&self, target: &Target, asked: &Asked<'_>) -> Result<Response<Incoming>, Failure> {
        let (headers, sent) = (headers::to_server(asked.headers), target.sent());
        let sending = |request| self.upstream.send(request, sent);
        let answered = target.server.send(asked.method, &headers, &asked.body, sending).await?;
        answered.map_err(|Redirected| Failure::Redirected)
    }
}

/// Closes the agent's connection, so a CLI that keeps it open and goes on asking holds no more of the worker's. Logged
/// only for the `first` since one ended.
fn too_many(server: &Server, asked: &Asked<'_>, first: bool) -> Response<AnswerBody> {
    if first {
        warn!(name: "tool_server.too_many_under_way", server_id = %server.id, "A tool server is sent nothing more for now");
    }
    let mut refused = Failure::TooManyUnderWay.answer(server.label.as_str(), &asked.body);
    refused.headers_mut().insert(CONNECTION, HeaderValue::from_static("close"));
    refused
}

/// `None` unless the hub has another access token for it.
async fn renewed(server: &Server, target: &Target, asked: &Asked<'_>) -> Result<Option<Target>, Failure> {
    let Some(refused) = target.token() else { return Ok(None) };
    let renewing = RenewToolServer { server: server.id.clone(), refused };
    match asked.hub.renew_tool_server(asked.caller, renewing).await {
        Ok(renewed) => {
            let renewed = Server::new(renewed, Some(server));
            if renewed.route != server.route && !asked.can_follow_change() {
                return Err(Failure::Changed);
            }
            let renewed = renewed.target?;
            Ok((renewed.token() != Some(refused)).then_some(renewed))
        }
        Err(e) => {
            warn!(
                name: "tool_server.not_renewed",
                server_id = %server.id,
                error = e.message,
                "The hub gave no other access token for a tool server that refused the current one"
            );
            Ok(None)
        }
    }
}

async fn unless_refused(
    server: &Server,
    target: &Target,
    response: Response<Incoming>,
    asked: &Asked<'_>,
) -> Result<Response<Incoming>, Failure> {
    let status = response.status();
    if !matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Ok(response);
    }
    // Only what it says of a token the hub gave is the hub's to do something about.
    if status == StatusCode::FORBIDDEN
        && let Some(refused) = target.token()
        && let Some(wants) = access_wanted(response.headers())
    {
        let wants = AskForToolAccess { server: server.id.clone(), refused, wants };
        return Err(Failure::WantsAccess(access_to(wants, asked).await));
    }
    Err(Failure::Refused { sent: target.sent(), status })
}

/// The hub isn't told of a server that doesn't say which access it wants, since signing in again would ask for nothing
/// more.
async fn access_to(wants: AskForToolAccess, asked: &Asked<'_>) -> ToolAccess {
    if wants.wants.is_empty() {
        return ToolAccess::NotAskedFor;
    }
    let server_id = wants.server.clone();
    asked.hub.ask_for_tool_access(asked.caller, wants).await.unwrap_or_else(|e| {
        warn!(
            name: "tool_server.access_not_asked_for",
            %server_id,
            error = e.message,
            "The hub couldn't be told of a tool server that wants more access"
        );
        ToolAccess::SignInAgain
    })
}

fn passed_on(response: Response<Incoming>, body_of: impl FnOnce(Incoming) -> PassedOn) -> Response<AnswerBody> {
    let (parts, body) = response.into_parts();
    let mut answer = Response::new(Either::Right(Either::Left(body_of(body))));
    *answer.status_mut() = parts.status;
    *answer.headers_mut() = headers::to_agent(&parts.headers);
    answer
}
