//! The pane asks the app to make the workspace with an event, and the app tells it where one can be made, so it never
//! reaches into the app.

mod keeping;
mod opening;
pub(crate) use opening::FollowUp;
mod models;
mod request;
mod view;

pub(crate) use keeping::Keeping;

mod pane;

pub use pane::NewWorkspacePane;
pub(crate) use pane::{ModelsOffered, Offer, StartEvent};
pub use request::Request;
