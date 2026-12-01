//! Add project's dialog, on every hub: a search over the repositories the hub's GitHub accounts can see, the list of
//! them to pick from, a field for an address on another host, and, on this machine's hub, a folder here.
//! `client_core::add_project` holds and decides what it shows, and this draws that and passes on what's done.

mod dialog;
mod drawn;
mod rows;
mod window;

pub(crate) use dialog::{Adding, InPlace, Opened, open};
