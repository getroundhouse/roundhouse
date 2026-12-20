//! How a worker dials its hub, as `docs/decisions/workers-dial-the-hub.md` says. A ticket admits one worker, once, and
//! the hub then admits that worker only by its key, so one whose connection drops, or whose hub restarts, dials again
//! with the same ticket.

#[cfg(test)]
mod tests;

mod admission;
mod client;
mod ticket;
mod worker;

pub use admission::{
    Admission, Admitted, CLIENT_ALPN, DevicePaired, HubProtocol, NOT_LISTED, PAIR_ALPN, PairRequest, REVOKED,
    WORKER_ALPN,
};
pub use client::ClientProtocol;
pub use ticket::{HubAddress, Ticket, TicketError, TicketSecret, WorkerTicket};
pub use worker::WorkerProtocol;
