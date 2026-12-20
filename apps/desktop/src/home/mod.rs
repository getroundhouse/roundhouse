mod bar;

#[cfg(test)]
use client_core::workspace_order::Sort;

#[cfg(test)]
mod tests;

mod projects;

#[cfg(test)]
use projects::listed;
pub(crate) use projects::{ArchiveFilter, Home, Rows, SORTS, archive_label, arrange, page};
