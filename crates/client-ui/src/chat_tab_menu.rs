//! What a right-click offers on a chat's tab.

use client_core::marking::Mark;
use gpui_kit::assets::IconName;
use gpui_kit::{App, Window};
use look::{Menu, menu_row};
use protocol::link::Link;
use protocol::model::ChatId;

use crate::link_menu::copy_link;
use crate::workspace_menu::first_rows;
use crate::{Choose, choosing};

pub struct ChatTabMenu {
    pub chat: ChatId,
    pub marking: Option<(Mark, Choose)>,
    pub rename: Choose,
    /// `None` with no agent running.
    pub restart: Option<Choose>,
    pub close: Choose,
}

impl ChatTabMenu {
    pub fn rows(&self, menu: Menu, _: &mut Window, _: &mut App) -> Menu {
        let menu = first_rows(menu, self.marking.as_ref(), &self.rename).row(copy_link(&Link::Chat(self.chat.clone())));
        let menu = match &self.restart {
            Some(restart) => menu.row(choosing(menu_row("Restart agent").icon(IconName::RotateCcw), restart)),
            None => menu,
        };
        menu.separator().row(choosing(menu_row("Close tab").icon(IconName::Close).removes(), &self.close))
    }
}
