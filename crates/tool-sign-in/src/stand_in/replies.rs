use http::Response;
use http::header::{CONTENT_TYPE, LOCATION, SET_COOKIE};
use http_body_util::Full;
use hyper::body::Bytes;
use serde_json::{Value, json};

/// Each sets a cookie, which no client should send back, and a redirect is to `/moved`.
pub(super) type Reply = Response<Full<Bytes>>;

pub(super) fn said(status: u16, body: &Value) -> Reply {
    reply(status, Some(body.to_string()))
}

pub(super) fn status(status: u16) -> Reply {
    reply(status, None)
}

/// An error reply, with a description, which the client should leave out of what it says.
pub(super) fn oauth_error(error: &str) -> Reply {
    said(400, &json!({"error": error, "error_description": "made up"}))
}

fn reply(status: u16, body: Option<String>) -> Reply {
    let reply = Response::builder().status(status).header(CONTENT_TYPE, "application/json");
    let reply = reply.header(SET_COOKIE, "made-up=1");
    let moved = (300..400).contains(&status);
    let reply = if moved { reply.header(LOCATION, "/moved") } else { reply };
    reply.body(Full::new(body.unwrap_or_default().into())).unwrap()
}
