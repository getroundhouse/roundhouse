//! Asks are sent in order from the terminal's thread, so a key pressed after a new size reaches a program that has
//! it. Replies are waited for on another thread, so the terminal's thread goes on taking pictures meanwhile.

use std::time::Instant;

use protocol::client::terminals::TerminalFit;
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::TerminalId;
use protocol::terminal::reads::{ReadResult, SelectionPage, TerminalsClient};
use protocol::terminal::{
    Numbering, RowNumber, TerminalBounds, TerminalBoundsReply, TerminalPoint, TerminalRows, TerminalRowsReply,
    TerminalSize, TerminalText,
};

use super::following::Held;
use super::given::Given;
use super::window::{Ask, Replied, Step};
use crate::client::follow::Giver;
use crate::client::sent_call::SentCall;
use crate::client::{Connection, Result};

type Read<T> = rrpc::Result<rrpc::PendingQuery<ReadResult<T>>>;

fn terminals(connection: &Connection, deadline: Instant) -> rrpc::Result<TerminalsClient> {
    Ok(TerminalsClient::new(connection.ready_application()?.client(deadline)))
}

fn reply<T>(sent: Read<T>) -> Option<T> {
    sent.ok()?.wait().ok()?.ok()
}

pub(super) enum Waiting {
    Rows {
        numbering: Numbering,
        from: RowNumber,
        sent: Read<TerminalRowsReply>,
    },
    Fit {
        size: TerminalSize,
        asked: Vec<TerminalPoint>,
        sent: SentCall<TerminalFit>,
    },
    Bounds {
        step: Step,
        sent: Read<TerminalBoundsReply>,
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
    let reads = || terminals(connection, Instant::now() + RPC_TIMEOUT);
    Ok(Some(match ask {
        Ask::Typed(typed) => {
            connection.terminal_typed(&id, typed)?;
            return Ok(None);
        }
        Ask::Rows { numbering, from, count } => {
            let request = TerminalRows { id, numbering, from, count };
            let sent = reads().and_then(|client| client.rows(request).enqueue());
            Waiting::Rows { numbering, from, sent }
        }
        Ask::Fit { size, numbering, keep } => {
            let sent = connection.send_call(TerminalFit { id, size, numbering, keep: keep.clone() })?;
            Waiting::Fit { size, asked: keep, sent }
        }
        Ask::Bounds { numbering, at, of, step } => {
            let request = TerminalBounds { id, numbering, at, of };
            let sent = reads().and_then(|client| client.bounds(request).enqueue());
            Waiting::Bounds { step, sent }
        }
    }))
}

pub(super) fn start(waiting: flume::Receiver<(Connection, Waiting)>, giver: Giver<Held>) {
    let wait = move || {
        while let Ok((connection, next)) = waiting.recv() {
            let read = |reply| Given::Replied(connection.read_origin(), reply);
            let answer = match next {
                Waiting::Rows { numbering, from, sent } => read(Replied::Rows { numbering, from, reply: reply(sent) }),
                Waiting::Fit { size, asked, sent } => {
                    let fit = sent.reply().map_or(Replied::Failed, |reply| Replied::Fit { size, asked, reply });
                    Given::Fitted(fit)
                }
                Waiting::Bounds { step, sent } => read(Replied::Bounds { step, reply: reply(sent) }),
                Waiting::Copy { deadline, request, reply } => {
                    let numbering = request.numbering;
                    // What fails copies nothing, as a copy with nothing selected does.
                    let Some(text) = copied(&connection, request, deadline) else { continue };
                    read(Replied::Copied { numbering, text, reply })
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
    let mut text = String::new();
    let mut continuing = None;
    loop {
        let client = terminals(connection, deadline).ok()?;
        let SelectionPage { record, page } = reply(client.text(request.clone(), continuing).enqueue())?;
        continuing = Some(record);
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
