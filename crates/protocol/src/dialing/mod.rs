//! How a worker dials its hub, as `docs/decisions/workers-dial-the-hub.md` says. A ticket admits one worker, once, and
//! the hub then admits that worker by its key alone, so one whose connection drops, or whose hub restarts, dials again
//! with the same ticket.

#[cfg(test)]
mod tests;

mod admission;
mod ticket;

pub use admission::{Admission, Admitted, CLIENT_ALPN, DevicePaired, PAIR_ALPN, PairRequest, WORKER_ALPN};
pub use ticket::{HubAddress, Ticket, TicketError, TicketSecret, WorkerTicket};
