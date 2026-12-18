//! What's open is kept apart from how it's laid out, so a change of width opens nothing again.

use std::cell::Cell;

use gpui_kit::{Entity, ScrollHandle, Subscription};
use protocol::model::ProjectId;

use super::drawer::{Drawer, Pan};
use crate::chat::ChatView;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Panel {
    Hub,
    NewWorkspace,
    /// Pairing with another hub, while one's paired.
    Pairing,
    Settings,
}

pub(super) struct OpenChat {
    pub(super) chat: Entity<ChatView>,
    pub(super) drawer: Drawer,
    pub(super) _events: Subscription,
}

#[derive(Default)]
pub(super) struct Open {
    pub(super) chat: Option<OpenChat>,
    pub(super) panel: Option<Panel>,
    pub(super) project: Option<ProjectInList>,
    pub(super) scroll: ScrollHandle,
    pub(super) searching: bool,
    pub(super) pan: Option<Pan>,
}

pub(super) struct ProjectInList {
    pub(super) id: ProjectId,
    revealed: Cell<bool>,
}

impl ProjectInList {
    pub(super) fn reveal(&self, scroll: &ScrollHandle, index: usize) {
        if !self.revealed.replace(true) {
            scroll.scroll_to_top_of_item(index);
        }
    }
}

impl Open {
    pub(super) fn project(id: ProjectId) -> Self {
        Self { project: Some(ProjectInList { id, revealed: Cell::new(false) }), ..Self::default() }
    }
}
