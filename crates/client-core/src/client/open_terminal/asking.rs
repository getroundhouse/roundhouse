//! Asks are sent in order from the terminal's thread, so a key pressed after a new size reaches a program that has
//! it. Replies are waited for on another thread, so the terminal's thread goes on taking pictures meanwhile.

use std::time::Instant;

use protocol::client::terminals::{TerminalBounds, TerminalFit, TerminalRows};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::TerminalId;
use protocol::terminal::{Numbering, RowNumber, TerminalPoint, TerminalSize, TerminalText};

use super::following::Held;
use super::given::Given;
use super::window::{Ask, Replied, Step};
use crate::client::follow::Giver;
use crate::client::sent_call::SentCall;
use crate::client::terminals::TerminalRead;
use crate::client::{Connection, Result};

pub(super) enum Waiting {
    Rows {
        numbering: Numbering,
        from: RowNumber,
        sent: Result<TerminalRead<TerminalRows>>,
    },
    Fit {
        size: TerminalSize,
        asked: Vec<TerminalPoint>,
        sent: SentCall<TerminalFit>,
    },
    Bounds {
        step: Step,
        sent: Result<TerminalRead<TerminalBounds>>,
    },
    /// The text of what's selected, a page at a time, to send to `reply` once it's all come.
    Copy {
        deadline: Instant,
        request: TerminalText,
        reply: flume::Sender<String>,
    },
}

/// `None` for what has no reply to wait for.
pub(super) fn send(connection: &Connection, id: &TerminalId, ask: Ask) -> Result<Option<Waiting>> {
    let id = id.clone();
    Ok(Some(match ask {
        Ask::Typed(typed) => {
            connection.terminal_typed(&id, typed)?;
            return Ok(None);
        }
        Ask::Rows { numbering, from, count } => {
            Waiting::Rows { numbering, from, sent: connection.send_rows(TerminalRows { id, numbering, from, count }) }
        }
        Ask::Fit { size, numbering, keep } => {
            let sent = connection.send_call(TerminalFit { id, size, numbering, keep: keep.clone() })?;
            Waiting::Fit { size, asked: keep, sent }
        }
        Ask::Bounds { numbering, at, of, step } => {
            Waiting::Bounds { step, sent: connection.send_bounds(TerminalBounds { id, numbering, at, of }) }
        }
    }))
}

pub(super) fn start(waiting: flume::Receiver<(Connection, Waiting)>, giver: Giver<Held>) {
    let wait = move || {
        while let Ok((connection, next)) = waiting.recv() {
            let read = |reply| Given::Replied(connection.read_origin(), reply);
            let answer = match next {
                Waiting::Rows { numbering, from, sent } => {
                    let reply = sent.ok().and_then(TerminalRead::reply);
                    read(Replied::Rows { numbering, from, reply })
                }
                Waiting::Fit { size, asked, sent } => {
                    let fit = sent.reply().map_or(Replied::Failed, |reply| Replied::Fit { size, asked, reply });
                    Given::Fitted(fit)
                }
                Waiting::Bounds { step, sent } => {
                    let reply = sent.ok().and_then(TerminalRead::reply);
                    read(Replied::Bounds { step, reply })
                }
                Waiting::Copy { deadline, request, reply } => {
                    let numbering = request.numbering;
                    // What fails copies nothing, as a copy with nothing selected does.
                    let first = connection.application_client().map(|_| request.range.from.row);
                    let Some(text) = copied(&connection, request, deadline) else { continue };
                    read(Replied::Copied { numbering, first, text, reply })
                }
            };
            if !giver.give(|held| held.given.give(answer)) {
                return;
            }
        }
    };
    // Without it, the window waits for no reply, and asks for nothing more of the hub.
    let _ = std::thread::Builder::new().name("terminal replies".to_string()).spawn(wait);
}

fn copied(connection: &Connection, mut request: TerminalText, mut deadline: Instant) -> Option<String> {
    let first = request.range.from.row;
    let mut text = String::new();
    let mut continuing = None;
    loop {
        let (record, page) = connection.terminal_text(request.clone(), first, continuing, deadline)?;
        continuing = record;
        if page.numbering != request.numbering {
            return None;
        }
        text.push_str(&page.text);
        let Some(rest) = page.rest else { return Some(text) };
        if rest.row <= request.range.from.row || rest > request.range.to || rest.col != 0 {
            return None;
        }
        if !page.joins {
            text.push('\n');
        }
        request.range.from = rest;
        deadline = Instant::now() + RPC_TIMEOUT;
    }
}
