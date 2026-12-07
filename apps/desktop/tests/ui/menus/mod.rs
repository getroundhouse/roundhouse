//! Hiding, minimizing and zooming happen in macOS, which a headless window doesn't have, so for those the tests stop at
//! the action.

#![cfg(test)]

#[cfg(not(target_os = "macos"))]
mod drawn;
mod file_and_view;

mod bindings;
mod expected;

#[cfg(not(target_os = "macos"))]
use bindings::with_a_repository;
pub(crate) use bindings::{
    CHECK_FOR_UPDATES, QUIT, SETTINGS, bound_where_focus_is, can_find, choose, enabled, every_key_bound_where_focus_is,
    items,
};
use bindings::{in_a_workspace, key, keyed, on};
