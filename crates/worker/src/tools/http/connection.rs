use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http_body_util::{BodyExt, LengthLimitError, Limited};
use hyper::body::Incoming;
use hyper::header::{ALLOW, AUTHORIZATION, HOST, HeaderMap, HeaderName, HeaderValue, ORIGIN, WWW_AUTHENTICATE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use protocol::model::ToolServerId;
use protocol::worker::ToolsToken;
use tokio::net::TcpStream;
use tracing::debug;

use super::super::mcp::{Headers, Said, Served};
use super::super::{BROWSER_PATH, COMPUTER_PATH, PATH, Tools, mcp, proxy};
use super::{AnswerBody, empty, whole};
use crate::tools::Caller;

/// Far more than any call to these tools carries, which is a few kilobytes.
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// A call to a tool server can carry a file. Four times the 4 MB a server on MCP's TypeScript SDK takes by default, so
/// a message too large is nearly always its server's to refuse.
const MAX_PROXIED_BODY_BYTES: usize = 16 * 1024 * 1024;

/// Local agents send headers and bodies promptly. Limit each read so a stalled request can't
/// hold a connection the worker's other agents need. A response can stream indefinitely.
pub(super) const READ_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) const VERSION_HEADER: HeaderName = HeaderName::from_static("mcp-protocol-version");
pub(super) const METHOD_HEADER: HeaderName = HeaderName::from_static("mcp-method");
const NAME_HEADER: HeaderName = HeaderName::from_static("mcp-name");

pub(in super::super) async fn serve_connection(stream: TcpStream, tools: Arc<Tools>, port: u16) {
    let service = service_fn(move |request: Request<Incoming>| {
        let tools = tools.clone();
        async move {
            let (parts, body) = request.into_parts();
            Ok::<_, Infallible>(respond(&tools, port, &parts.method, &parts.uri, &parts.headers, body).await)
        }
    });
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(READ_TIMEOUT);
    if let Err(e) = http.serve_connection(TokioIo::new(stream), service).await {
        debug!(name: "tools.connection_ended", error = %e, "A connection to the worker's tools ended");
    }
}

pub(super) enum Route {
    Roundhouse,
    Local(Served),
    Server(ToolServerId),
}

impl Route {
    fn of(path: &str) -> Option<Self> {
        match path {
            PATH => Some(Route::Roundhouse),
            BROWSER_PATH => Some(Route::Local(Served::Browser)),
            COMPUTER_PATH => Some(Route::Local(Served::Computer)),
            _ => proxy::server_in(path).map(Route::Server),
        }
    }

    fn methods(&self) -> &'static [Method] {
        match self {
            Route::Roundhouse | Route::Local(_) => &[Method::POST],
            Route::Server(_) => &proxy::METHODS,
        }
    }

    pub(super) fn max_body_bytes(&self) -> usize {
        match self {
            Route::Roundhouse | Route::Local(_) => MAX_BODY_BYTES,
            Route::Server(_) => MAX_PROXIED_BODY_BYTES,
        }
    }
}

/// Refuses what isn't from one of this worker's agents before reading the body.
pub(super) async fn respond<B>(
    tools: &Tools,
    port: u16,
    method: &Method,
    uri: &hyper::Uri,
    headers: &HeaderMap,
    body: B,
) -> Response<AnswerBody>
where
    B: hyper::body::Body,
    B::Error: std::error::Error + Send + Sync + 'static,
{
    // A web page can reach 127.0.0.1 too, under a domain it controls that leads here, and says where it's from.
    if !is_local(headers.get(HOST), port) || headers.contains_key(ORIGIN) {
        return empty(StatusCode::FORBIDDEN);
    }
    let Some(route) = Route::of(uri.path()) else { return empty(StatusCode::NOT_FOUND) };
    if !route.methods().contains(method) {
        return not_allowed(route.methods());
    }
    let Some(caller) = caller_for(tools, &route, headers) else {
        let mut refused = empty(StatusCode::UNAUTHORIZED);
        refused.headers_mut().insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return refused;
    };
    // Bound before the body is read, so a redial meanwhile can't change which hub allows it.
    let link = tools.hub.link();
    let turn = *caller.turn.borrow();
    let limited = Limited::new(body, route.max_body_bytes());
    let read = async {
        let body =
            tokio::time::timeout(READ_TIMEOUT, limited.collect()).await.map_err(|_| StatusCode::REQUEST_TIMEOUT)?;
        match body {
            Ok(body) => Ok(body.to_bytes()),
            Err(e) if e.is::<LengthLimitError>() => Err(StatusCode::PAYLOAD_TOO_LARGE),
            Err(_) => Err(StatusCode::BAD_REQUEST),
        }
    };
    async {
        Ok(match route {
            Route::Roundhouse => super::discovery::respond(tools, &caller, turn, headers, &read.await?).await,
            Route::Local(served) => {
                let reply = mcp::local(served, tools, link, &caller, &headers_of(headers), &read.await?).await;
                built_in(&caller, served.name(), reply.into())
            }
            Route::Server(id) => {
                let route = uri.query().map(uuid::Uuid::parse_str).transpose().map_err(|_| StatusCode::NOT_FOUND)?;
                let asked =
                    proxy::Asked { route, method, headers, body: read.await?, caller: &caller, hub: &tools.hub };
                tools.proxy.forward(&id, asked).await
            }
        })
    }
    .await
    .unwrap_or_else(empty)
}

pub(super) fn built_in(caller: &Caller, server: &str, response: protocol::mcp::Response) -> Response<AnswerBody> {
    let status = StatusCode::from_u16(response.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let Some(body) = response.body else { return empty(status) };
    if let Some(result) = body.get("result") {
        caller.listed(server, result);
    }
    whole(status, HeaderValue::from_static("application/json"), body.to_string())
}

fn not_allowed(allowed: &[Method]) -> Response<AnswerBody> {
    let mut refused = empty(StatusCode::METHOD_NOT_ALLOWED);
    for method in allowed.iter().filter_map(|method| HeaderValue::from_str(method.as_str()).ok()) {
        refused.headers_mut().append(ALLOW, method);
    }
    refused
}

fn is_local(host: Option<&HeaderValue>, port: u16) -> bool {
    let Some(host) = host.and_then(|host| host.to_str().ok()) else { return false };
    host.eq_ignore_ascii_case(&format!("127.0.0.1:{port}")) || host.eq_ignore_ascii_case(&format!("localhost:{port}"))
}

fn caller_for(tools: &Tools, route: &Route, headers: &HeaderMap) -> Option<Arc<Caller>> {
    let said = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = said.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = ToolsToken::new(token.trim());
    match route {
        Route::Local(Served::Computer) => tools.computers.caller_for(&token),
        Route::Roundhouse | Route::Local(Served::Browser) | Route::Server(_) => tools.caller_for(&token),
    }
}

pub(super) fn headers_of(headers: &HeaderMap) -> Headers {
    Headers {
        version: plain(headers, &VERSION_HEADER),
        method: plain(headers, &METHOD_HEADER),
        name: match plain(headers, &NAME_HEADER) {
            Said::Value(name) => decoded(&name),
            said @ (Said::Nothing | Said::Unreadable) => said,
        },
    }
}

fn plain(headers: &HeaderMap, name: &HeaderName) -> Said {
    match headers.get(name).map(HeaderValue::to_str) {
        None => Said::Nothing,
        Some(Ok(value)) => Said::Value(value.to_string()),
        Some(Err(_)) => Said::Unreadable,
    }
}

/// A name that isn't plain ASCII comes as `=?base64?…?=`, Streamable HTTP's way of carrying it in a header.
pub(super) fn decoded(name: &str) -> Said {
    let Some(encoded) = name.strip_prefix("=?base64?").and_then(|rest| rest.strip_suffix("?=")) else {
        return Said::Value(name.to_string());
    };
    match STANDARD.decode(encoded).ok().and_then(|bytes| String::from_utf8(bytes).ok()) {
        Some(name) => Said::Value(name),
        None => Said::Unreadable,
    }
}
