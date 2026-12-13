use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http_body_util::{BodyExt, LengthLimitError, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{ALLOW, AUTHORIZATION, HOST, HeaderMap, HeaderName, HeaderValue, ORIGIN, WWW_AUTHENTICATE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use protocol::model::ToolServerId;
use protocol::worker::ToolsToken;
use tokio::net::TcpStream;
use tracing::debug;

use super::super::mcp::{Code, Headers, Reply, Said, Served};
use super::super::{BROWSER_PATH, COMPUTER_PATH, PATH, Tools, mcp, proxy};
use super::{AnswerBody, empty, whole};
use crate::tools::Caller;

/// Far more than any call to these tools carries, which is a few kilobytes.
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// A call to a tool server can carry a file. Four times the 4 MB a server on MCP's TypeScript SDK takes by default, so
/// a message too large is nearly always its server's to refuse.
const MAX_PROXIED_BODY_BYTES: usize = 16 * 1024 * 1024;

/// An agent on this machine sends a request's headers at once, so a connection that hasn't is closed, rather than
/// holding a descriptor the worker's agents, git and scripts need too.
const HEADERS_TIMEOUT: Duration = Duration::from_secs(30);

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
    http.timer(TokioTimer::new()).header_read_timeout(HEADERS_TIMEOUT);
    if let Err(e) = http.serve_connection(TokioIo::new(stream), service).await {
        debug!(name: "tools.connection_ended", error = %e, "A connection to the worker's tools ended");
    }
}

pub(super) enum Route {
    /// A server the worker answers itself, rather than passes on to one of the hub's.
    Own(Served),
    Server(ToolServerId),
}

impl Route {
    fn of(path: &str) -> Option<Self> {
        match path {
            PATH => Some(Route::Own(Served::Roundhouse)),
            BROWSER_PATH => Some(Route::Own(Served::Browser)),
            COMPUTER_PATH => Some(Route::Own(Served::Computer)),
            _ => proxy::server_in(path).map(Route::Server),
        }
    }

    fn methods(&self) -> &'static [Method] {
        match self {
            Route::Own(_) => &[Method::POST],
            Route::Server(_) => &proxy::METHODS,
        }
    }

    pub(super) fn max_body_bytes(&self) -> usize {
        match self {
            Route::Own(_) => MAX_BODY_BYTES,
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
    let Some(caller) = caller_for(tools, headers) else {
        let mut refused = empty(StatusCode::UNAUTHORIZED);
        refused.headers_mut().insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return refused;
    };
    let body = match Limited::new(body, route.max_body_bytes()).collect().await {
        Ok(body) => body.to_bytes(),
        Err(e) if e.is::<LengthLimitError>() => return empty(StatusCode::PAYLOAD_TOO_LARGE),
        Err(_) => return empty(StatusCode::BAD_REQUEST),
    };
    match route {
        Route::Own(served) => call(served, tools, &caller, headers, &body).await,
        Route::Server(id) => {
            let asked = proxy::Asked { method, headers, body, caller: &caller, asks: &tools.asks };
            tools.proxy.forward(&id, asked).await
        }
    }
}

async fn call(
    served: Served,
    tools: &Tools,
    caller: &Arc<Caller>,
    headers: &HeaderMap,
    body: &Bytes,
) -> Response<AnswerBody> {
    match mcp::answer(served, tools, caller, &headers_of(headers), body).await {
        Reply::Accepted => empty(StatusCode::ACCEPTED),
        Reply::Answer(answer) => {
            let status = match &answer.outcome {
                Ok(result) => {
                    caller.listed(served, result);
                    StatusCode::OK
                }
                Err(error) => status_of(error.code),
            };
            whole(status, HeaderValue::from_static("application/json"), answer.to_json().to_string())
        }
    }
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

fn caller_for(tools: &Tools, headers: &HeaderMap) -> Option<Arc<Caller>> {
    let said = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = said.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    tools.caller_for(&ToolsToken::new(token.trim()))
}

fn headers_of(headers: &HeaderMap) -> Headers {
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

/// Streamable HTTP's status for each error: a request it can't take is a bad one, and a method it doesn't have isn't
/// found. An error from a method it has is that method's answer.
fn status_of(code: Code) -> StatusCode {
    match code {
        Code::Parse | Code::InvalidRequest | Code::HeaderMismatch | Code::UnsupportedVersion => StatusCode::BAD_REQUEST,
        Code::MethodNotFound => StatusCode::NOT_FOUND,
        Code::InvalidParams | Code::Internal | Code::MissingCapability => StatusCode::OK,
    }
}
