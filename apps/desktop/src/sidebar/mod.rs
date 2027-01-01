use client_core::this_device::Layout;

mod drag;
mod fold;
mod footer;
mod heading;
mod hub;
pub(crate) use hub::{compact, render as switcher, standalone};
mod grouping;
mod kept;
mod layout;
mod nav;
mod plus;
mod project;
mod row;
mod sections;
mod standing;
mod unread;

pub(crate) use footer::CHANGELOG;
pub(crate) use kept::Kept;
pub(crate) use nav::navigation;
pub(crate) use row::{doing, row_menu, warning_popover};
pub(crate) use standing::{Standing, needing_a_look, standing};

mod workspace_list;
#[cfg(test)]
use workspace_list::places;
pub(super) use workspace_list::row_icon;
use workspace_list::{GROUP_GAP, Heights, LINE_GAP, LIST_PAD, Line, LineId, has_line};
pub(crate) use workspace_list::{SORTS, arrange, first_in, listed, lists, render, shown};
