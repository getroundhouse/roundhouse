//! One end of a link between two processes, such as a hub and a worker.
//!
//! A [`Link`] is held for as long as this end knows the other, and connections come and go under it: whoever has
//! one hands it to [`Link::carry`]. What crosses is one of four kinds, and which a request is, its type says:
//!
//! - **What has to arrive,** because it changes something: [`Link::deliver`] for a request, which is answered once,
//!   and [`Link::tell`] for what asks for nothing. Each is kept and sent again until the other end has it, and the
//!   other end takes it once for as long as it runs. A link is kept in memory, so an end that starts again takes
//!   again what it hadn't answered, or hadn't said it was done with. What it recorded of each is what tells it so,
//!   as `docs/principles/protocol.md` asks of a request that changes something.
//! - **What only reads:** [`Link::read`], which fails with its connection.
//! - **What's only said:** [`Link::say`], which goes nowhere with no connection.
//! - **What each connection starts with:** [`Link::hold`] for what the other end needs first, and [`Link::picture`]
//!   for what comes after everything kept.
//!
//! All of it crosses in the order it was sent. The other end's comes out of [`Arrivals`], in the order it sent it.
//!
//! The rules are `delivery`'s, which has no IO: this crate is the tasks, the waiting and the types around its
//! [`End`](delivery::End). How a frame is read and written is the protocol's, as [`Reads`] and [`Writes`].

#![warn(clippy::wildcard_enum_match_arm)]

mod arrivals;
mod asked;
mod carrying;
mod link;
mod request;
mod shared;
mod wire;

pub use arrivals::{Arrivals, Arrived, Replying, Taken};
pub use asked::Delivery;
pub use carrying::Ended;
pub use delivery::{CallId, Connection, Frame, Number, Numbering, Stamp, Withdrawn};
pub use link::Link;
pub use request::{Failed, MustArrive, OnlyReads, Request, Unread};
pub use wire::{Reads, Writes};
