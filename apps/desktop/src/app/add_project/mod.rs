//! `client_core::add_project` holds and decides what the dialog shows, and this draws that and passes on what's done.

mod choices;
mod creation;
mod dialog;
mod drawn;
mod editor;
mod pictures;
mod rows;
mod window;

pub(crate) use dialog::{Adding, Opened, open};

mod removal;
