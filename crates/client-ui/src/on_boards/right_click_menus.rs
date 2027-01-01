//! Each thing's right-click menu, open.

use std::rc::Rc;
use std::sync::Arc;

use client_core::marking::Mark;
use gpui_kit::component::h_flex;
use gpui_kit::{AnyView, App, Image, ImageFormat, IntoElement as _, ParentElement as _, Styled as _, Window};
use look::on_boards::Undecided;
use look::{Menu, Type, Typeset as _};
use protocol::link::Link;

use crate::{
    ChatTabMenu, Choose, FileIs, FileMenu, FilePlace, ImageFile, ImageMenu, ProjectMenu, archived_workspace_rows,
    copy_reply_row, copy_selected_row, roundhouse_link_rows, web_link_rows,
};

type Show = fn(&mut Window, &mut App, Populate) -> AnyView;
type Populate = Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;

#[derive(Clone, Copy)]
pub enum RightClicked {
    /// One a reply points to in the worktree.
    ReplyImage,
    /// One with no file in the worktree, such as a pasted one or a tool's.
    LooseImage,
    Diagram,
    /// Before the prompt's sent.
    AttachedImage,
    WebLink,
    SelectedText,
    ReplyText,
    /// A workspace's, a chat's, a proposal's or a project's.
    RoundhouseChip,
    File(FilePlace, FileIs),
    /// In a workspace on another machine.
    FileElsewhere,
    ChatTab,
    ProjectHeading,
    /// On Home.
    ArchivedWorkspace,
}

fn nothing() -> Choose {
    Rc::new(|_, _| {})
}

fn file(place: FilePlace, is: FileIs, here: bool, menu: Menu) -> Menu {
    FileMenu { place, is, here }.rows(menu, |_, _, _| {})
}

impl RightClicked {
    fn rows(self, menu: Menu, window: &mut Window, cx: &mut App) -> Menu {
        let image = || {
            let image = Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new()));
            ImageMenu::new(ImageFile::new("home.png", image))
        };
        match self {
            Self::ReplyImage => {
                image().with(|menu, _, _| file(FilePlace::Picture, FileIs::File, true, menu)).rows(menu, window, cx)
            }
            Self::LooseImage => image().rows(menu, window, cx),
            Self::Diagram => image().of_diagram("flowchart TD").rows(menu, window, cx),
            Self::AttachedImage => image().removed_by(nothing()).rows(menu, window, cx),
            Self::WebLink => web_link_rows(menu, "https://docs.rs"),
            Self::SelectedText => menu.row(copy_selected_row()),
            Self::ReplyText => menu.row(copy_reply_row("The signal is clear.")),
            Self::RoundhouseChip => roundhouse_link_rows(menu, &Link::Chat("review".into()), |_| {}, window),
            Self::File(place, is) => file(place, is, true, menu),
            Self::FileElsewhere => file(FilePlace::AllFiles, FileIs::File, false, menu),
            Self::ChatTab => ChatTabMenu {
                chat: "review".into(),
                marking: Some((Mark::Unread, nothing())),
                rename: nothing(),
                restart: Some(nothing()),
                close: nothing(),
            }
            .rows(menu, window, cx),
            Self::ProjectHeading => {
                ProjectMenu { project: "signals".into(), new_workspace: nothing(), settings: nothing() }
                    .rows(menu, window, cx)
            }
            Self::ArchivedWorkspace => archived_workspace_rows(menu, &"points".into(), &nothing(), false),
        }
    }
}

pub fn right_click_menu(on: RightClicked, show: Show) -> Undecided {
    Undecided::new(move |window, cx| {
        let menu = show(window, cx, Box::new(move |menu, window, cx| on.rows(menu, window, cx)));
        let text = look::colors(cx).text;
        h_flex().text_color(text).typeset(Type::Body, window).child(menu).into_any_element()
    })
}
