//! The dialog asks the app to make the workspace with an event, and the app tells it where one can be made, so it never
//! reaches into the app.

mod keeping;
mod models;
mod request;
mod view;

pub(crate) use keeping::Keeping;

mod dialog;

pub use dialog::NewWorkspaceDialog;
pub(crate) use dialog::{DialogEvent, ModelsOffered, Offer, open};
pub use request::Request;
