use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use client_core::marking::Mark;
use client_core::moving::doing;
use client_core::{Hub, ListWatch};
use gpui_kit::assets::IconName;
use gpui_kit::{App, Task, WeakEntity, Window};
use protocol::client::chat_lists::{ChatList, ChatRow, WorkspaceRow};
use protocol::link::Link;
use protocol::model::WorkspaceId;

use crate::link_menu::copy_link;
use crate::mark_row;

pub type Choose = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct WorkspaceMenu {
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
    /// Opening the menu reads just this workspace. Keep the replies offered for marking fixed until it closes.
    pub fn of<V: 'static>(
        self,
        workspace: &WorkspaceRow,
        hub: Option<Hub>,
        owner: WeakEntity<V>,
        marking: impl Fn(&[ChatRow], &App) -> Option<(Mark, Choose)> + 'static,
    ) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
        let id = workspace.id.clone();
        let rows = Rc::new(self.rows(workspace));
        let marking = Rc::new(marking);
        move |menu, window, cx| {
            let reach = look::Reach::of(window);
            let Some(hub) = &hub else { return rows(menu, reach, None) };
            let list = hub.chat_list(&id);
            match list.fresh() {
                Ok(Some(value)) => rows(menu, reach, marking(&value.chats, cx)),
                Err(_) => rows(menu, reach, None),
                Ok(None) => {
                    let (rows, marking) = (rows.clone(), marking.clone());
                    let reading = read_for_menu(list, &menu.open(), &owner, cx);
                    menu.loading("Loading…", reading, window, cx, move |menu, value, cx| {
                        let mark = value.and_then(|list| marking(&list.chats, cx));
                        rows(menu, reach, mark)
                    })
                }
            }
        }
    }

    /// Archiving goes apart and last, as a row that removes something does. A new title needs one to replace, which the
    /// first prompt gives.
    fn rows(
        self,
        workspace: &WorkspaceRow,
    ) -> impl Fn(look::Menu, look::Reach, Option<(Mark, Choose)>) -> look::Menu + 'static {
        let id = workspace.id.clone();
        let WorkspaceMenu { pin, rename, retitle, archive, retitling, archiving } = self;
        let going = doing(workspace.status).is_some();
        let cant_retitle = going || retitling || workspace.title.is_none();
        let cant_archive = going || archiving;
        move |menu, reach, marking| {
            let (retitle, archive) = (retitle.clone(), archive.clone());
            let regenerate = look::menu_row("Regenerate title").icon(IconName::PencilSparkles).off(cant_retitle);
            let menu = first_rows(menu, marking.as_ref(), &rename)
                .row(regenerate.on_choose(move |window, cx| retitle(window, cx)));
            let menu = if let Some((pinned, toggle)) = &pin {
                let toggle = toggle.clone();
                let (words, icon) =
                    if *pinned { ("Unpin workspace", IconName::PinOff) } else { ("Pin workspace", IconName::Pin) };
                menu.row(look::menu_row(words).icon(icon).on_choose(move |window, cx| toggle(window, cx)))
            } else {
                menu
            };
            let menu = match reach {
                look::Reach::Desk => menu.row(copy_link(&Link::Workspace(id.clone()))),
                look::Reach::Handheld => menu,
            };
            let row = look::menu_row("Archive").icon(IconName::Archive).removes().off(cant_archive);
            menu.separator().row(row.on_choose(move |window, cx| archive(window, cx)))
        }
    }
}

/// For an archived workspace, which is only read until it's restored.
pub fn archived_workspace_rows(menu: look::Menu, id: &WorkspaceId, restore: &Choose, off: bool) -> look::Menu {
    let row = look::menu_row("Restore").icon(IconName::ArchiveRestore).off(off);
    menu.row(choosing(row, restore)).row(copy_link(&Link::Workspace(id.clone())))
}

pub(crate) fn choosing(row: look::MenuRow, does: &Choose) -> look::MenuRow {
    let does = does.clone();
    row.on_choose(move |window, cx| does(window, cx))
}

/// What a chat's menu and a workspace's both start with.
pub(crate) fn first_rows(menu: look::Menu, marking: Option<&(Mark, Choose)>, rename: &Choose) -> look::Menu {
    let menu = match marking {
        Some((mark, does)) => menu.row(choosing(mark_row(*mark), does)),
        None => menu,
    };
    menu.row(choosing(look::menu_row("Rename…").icon(IconName::Pencil), rename))
}

fn read_for_menu<V: 'static>(
    list: ListWatch<ChatList>,
    opened: &look::OpenMenu,
    owner: &WeakEntity<V>,
    cx: &mut App,
) -> Task<Option<Arc<ChatList>>> {
    let (send, receive) = flume::bounded(1);
    let reading = cx.spawn(async move |_| {
        while let Ok(value) = list.fresh() {
            if let Some(value) = value {
                let _ = send.try_send(value);
                break;
            }
            if list.changed().recv_async().await.is_err() {
                break;
            }
        }
    });
    let _ = owner.update(cx, |_, cx| {
        let reading = Cell::new(Some(reading));
        opened.on_close(cx, move |_, _| drop(reading.take()));
    });
    cx.spawn(async move |_| receive.recv_async().await.ok())
}
