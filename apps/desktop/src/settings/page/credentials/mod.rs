//! Whose logins a project's agents use, with a tab for each service.

mod address;
mod aws;
mod manual_setup;
mod page;
mod role_draft;

pub(super) use page::page;
