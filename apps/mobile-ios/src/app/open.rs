//! What's open is kept apart from how it's laid out, so a change of width opens nothing again.

use std::cell::OnceCell;

use gpui_kit::{Entity, ScrollHandle, Subscription};
use protocol::model::ProjectId;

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
    pub(super) _events: Subscription,
}

#[derive(Default)]
pub(super) struct Open {
    pub(super) chat: Option<OpenChat>,
    pub(super) panel: Option<Panel>,
    pub(super) project: Option<ProjectInList>,
}

pub(super) struct ProjectInList {
    pub(super) id: ProjectId,
    scroll: OnceCell<ScrollHandle>,
}

impl ProjectInList {
    pub(super) fn reveal(&self, index: usize) -> &ScrollHandle {
        self.scroll.get_or_init(|| {
            let scroll = ScrollHandle::new();
            scroll.scroll_to_top_of_item(index);
            scroll
        })
    }
}

pub(super) enum OneAtATime<'a> {
    List,
    Panel(Panel),
    Chat(&'a Entity<ChatView>),
}

impl Open {
    pub(super) fn project(id: ProjectId) -> Self {
        Self { project: Some(ProjectInList { id, scroll: OnceCell::new() }), ..Self::default() }
    }

    pub(super) fn one_at_a_time(&self) -> OneAtATime<'_> {
        match (self.panel, &self.chat) {
            (Some(panel), _) => OneAtATime::Panel(panel),
            (None, Some(open)) => OneAtATime::Chat(&open.chat),
            (None, None) => OneAtATime::List,
        }
    }
}
