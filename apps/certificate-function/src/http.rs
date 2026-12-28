use std::net::IpAddr;

use anyhow::Context as _;
use lambda_http::http::StatusCode;
use lambda_http::request::RequestContext;
use lambda_http::{Body, Request, RequestExt as _, Response};
use public_address::{Answer, Refusal};
use tracing::error;

use crate::{Authority, Dns, Function, Table};

/// Answers a request API Gateway passed on, whose body is a `SignedRequest` in JSON.
pub async fn respond<T: Table, D: Dns, A: Authority>(
    function: &Function<T, D, A>,
    request: Request,
    now_ms: u64,
) -> Response<Body> {
    let answer = async {
        let from = from(&request)?;
        let answer = match serde_json::from_slice(request.body()) {
            Ok(request) => function.answer(&request, from, now_ms).await?,
            Err(_) => Answer::Refused { why: Refusal::Unreadable },
        };
        let status = match &answer {
            Answer::Done { .. } | Answer::NotYet { .. } => StatusCode::OK,
            Answer::Refused { .. } => StatusCode::FORBIDDEN,
        };
        anyhow::Ok((status, serde_json::to_string(&answer)?))
    };
    let (status, body) = answer.await.unwrap_or_else(|error| {
        error!(name: "certificate_function.failed", error = format!("{error:#}"), "A request failed");
        (StatusCode::INTERNAL_SERVER_ERROR, String::new())
    });
    let mut response = Response::new(Body::Text(body));
    *response.status_mut() = status;
    response
}

/// Where API Gateway took the request from. A header would be what the client says.
fn from(request: &Request) -> anyhow::Result<IpAddr> {
    let Some(RequestContext::ApiGatewayV2(context)) = request.request_context_ref() else {
        anyhow::bail!("the request didn't come from API Gateway");
    };
    context.http.source_ip.as_deref().context("the request has no address")?.parse().context("reading an address")
}
