//! Read discovery answers as the CLI receives them. Never hold a frame for a later one or change the answer,
//! even when it's too long to keep. Tool calls and the server's own messages are never read for the card.

use hyper::body::Incoming;
use hyper::{Response, StatusCode};
use protocol::capability::setup::{ServerIcon, ServerTool};
use protocol::model::ToolServerId;
use serde_json::Value;
use tokio::sync::mpsc;
use tool_server_http::{Events, LONGEST_ANSWER, is_stream};

use super::Asked;
use super::message::Message;
use super::server::Server;
use crate::tools::{Listing, Source};

pub(super) struct Observing {
    listings: mpsc::Sender<Listing>,
    request: Request,
    remaining: usize,
    reading: Reading,
}

struct Request {
    server: ToolServerId,
    id: Value,
    for_what: For,
}

enum For {
    Server { origin: String },
    Tools { cursor: Option<String> },
}

enum Reading {
    Stream(Events),
    Whole(Vec<u8>),
}

impl Observing {
    pub(super) fn for_request(
        server: &Server,
        asked: &Asked<'_>,
        response: &Response<Incoming>,
        message: Message<'_>,
    ) -> Option<Box<Self>> {
        if response.status() != StatusCode::OK || asked.caller.listings.is_closed() {
            return None;
        }
        let id = message.id?;
        let for_what = match message.method.as_ref() {
            "initialize" | "server/discover" => For::Server { origin: server.target.as_ref().ok()?.server.origin()? },
            "tools/list" => {
                let body: Value = serde_json::from_slice(&asked.body).ok()?;
                For::Tools { cursor: cursor(&body["params"]["cursor"]).ok()? }
            }
            _ => return None,
        };
        let request = Request { server: server.id.clone(), id, for_what };
        let reading =
            if is_stream(response.headers()) { Reading::Stream(Events::default()) } else { Reading::Whole(Vec::new()) };
        let listings = asked.caller.listings.clone();
        Some(Box::new(Self { listings, request, remaining: LONGEST_ANSWER, reading }))
    }

    pub(super) fn done(&mut self, bytes: &[u8], end: bool) -> bool {
        let Some(left) = self.remaining.checked_sub(bytes.len()) else { return true };
        self.remaining = left;
        let answer = match &mut self.reading {
            Reading::Whole(whole) => {
                whole.extend_from_slice(bytes);
                if !end {
                    return false;
                }
                self.request.answer(whole)
            }
            Reading::Stream(events) => bytes.iter().find_map(|byte| {
                let data = events.take(*byte)?;
                self.request.answer(&data)
            }),
        };
        if let Some(listing) = answer {
            let _sent = self.listings.try_send(listing);
            return true;
        }
        end
    }
}

impl Request {
    fn answer(&self, bytes: &[u8]) -> Option<Listing> {
        let answer: Value = serde_json::from_slice(bytes).ok()?;
        if answer["jsonrpc"] != "2.0" || answer["id"] != self.id || answer.get("error").is_some() {
            return None;
        }
        let result = answer.get("result")?.as_object()?;
        match &self.for_what {
            For::Server { origin } => {
                let info = result
                    .get("serverInfo")
                    .or_else(|| result.get("_meta")?.get("io.modelcontextprotocol/serverInfo"))?;
                let values = info["icons"].as_array().map_or(&[][..], Vec::as_slice);
                let icons = ServerIcon::at_origin(values, origin);
                Some(Listing::Icons { id: self.server.clone(), icons })
            }
            For::Tools { cursor: start } => {
                let values = result.get("tools")?.as_array()?;
                let tools = ServerTool::catalog(values);
                let next = cursor(result.get("nextCursor").unwrap_or(&Value::Null)).ok()?;
                let source = Source::Saved(self.server.clone());
                Some(Listing::Tools { source, tools, cursor: start.clone(), next })
            }
        }
    }
}

struct InvalidCursor;

/// An absent cursor starts or finishes a list. A malformed one mustn't do either.
fn cursor(value: &Value) -> Result<Option<String>, InvalidCursor> {
    if value.is_null() {
        return Ok(None);
    }
    let cursor = value.as_str().filter(|token| token.len() <= 4096).ok_or(InvalidCursor)?;
    Ok(Some(cursor.to_owned()))
}
