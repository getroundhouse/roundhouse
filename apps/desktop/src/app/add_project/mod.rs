//! `client_core::add_project` holds and decides what the dialog shows, and this draws that and passes on what's done.

mod design;
mod dialog;
mod drawn;
mod rows;
mod settled;
mod trial;
mod window;

pub(crate) use dialog::{Adding, InPlace, Opened, open};
