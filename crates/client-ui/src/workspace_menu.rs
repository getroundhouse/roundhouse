use std::rc::Rc;

use client_core::marking::Mark;
use client_core::moving::doing;
use gpui_kit::assets::IconName;
use gpui_kit::{App, Window};
use protocol::model::Workspace;

use crate::mark_row;

pub type Choose = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct WorkspaceMenu {
    /// `None` when no chat has a reply, as `client_core::marking` says.
    pub marking: Option<(Mark, Choose)>,
    pub pin: Option<(bool, Choose)>,
    pub rename: Choose,
    pub retitle: Choose,
    /// Archiving it, or asking first where the app does.
    pub archive: Choose,
    /// A new title is on its way, so asking for another would do nothing.
    pub retitling: bool,
    /// Waiting on the hub for something that keeps it from archiving this, such as archiving it.
    pub archiving: bool,
}

impl WorkspaceMenu {
    /// Archiving goes apart and last, as a row that removes something does. A new title needs one to replace, which the
    /// first prompt gives.
    pub fn of(self, workspace: &Workspace) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
        let id = workspace.id.clone();
        let WorkspaceMenu { marking, pin, rename, retitle, archive, retitling, archiving } = self;
        let going = doing(workspace.status).is_some();
        let cant_retitle = going || retitling || workspace.title.is_none();
        let cant_archive = going || archiving;
        let shared = marking_and_renaming(marking, rename);
        move |menu, window, cx| {
            let (retitle, archive) = (retitle.clone(), archive.clone());
            let regenerate = look::menu_row("Regenerate title").icon(IconName::PencilSparkles).off(cant_retitle);
            let menu = shared(menu, window, cx).row(regenerate.on_choose(move |window, cx| retitle(window, cx)));
            let menu = if let Some((pinned, toggle)) = &pin {
                let toggle = toggle.clone();
                let (words, icon) =
                    if *pinned { ("Unpin workspace", IconName::PinOff) } else { ("Pin workspace", IconName::Pin) };
                menu.row(look::menu_row(words).icon(icon).on_choose(move |window, cx| toggle(window, cx)))
            } else {
                menu
            };
            let menu = match look::Reach::of(window) {
                look::Reach::Desk => {
                    let id = id.clone();
                    let copy = look::menu_row("Copy link").icon(IconName::Link).copies();
                    menu.row(copy.on_choose(move |_, cx| crate::references::prompt_links::copy_workspace(&id, cx)))
                }
                look::Reach::Handheld => menu,
            };
            let row = look::menu_row("Archive").icon(IconName::Archive).removes().off(cant_archive);
            menu.separator().row(row.on_choose(move |window, cx| archive(window, cx)))
        }
    }
}

/// What a chat's menu offers, and a workspace's starts with.
pub fn marking_and_renaming(
    marking: Option<(Mark, Choose)>,
    rename: Choose,
) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
    move |menu, _, _| {
        let menu = match &marking {
            Some((mark, does)) => {
                let does = does.clone();
                menu.row(mark_row(*mark).on_choose(move |window, cx| does(window, cx)))
            }
            None => menu,
        };
        let rename = rename.clone();
        menu.row(look::menu_row("Rename…").icon(IconName::Pencil).on_choose(move |window, cx| rename(window, cx)))
    }
}
