//! Ticket admission grants a control link. Only a reconciled live run on this exact link can ask for
//! computer access. A chat can use only the current link to its workspace.

mod admitting;
mod link;

pub(super) use link::Service;
pub(crate) use link::WorkerDial;
pub use link::WorkerLinkV7;
