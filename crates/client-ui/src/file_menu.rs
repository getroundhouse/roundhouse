//! What a right-click offers on a file or a folder, wherever one is shown.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::{App, Window};
use look::{Menu, MenuRow, menu_row};

/// Where a file or a folder is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePlace {
    /// The picture of it in a reply, whose own menu starts with what copies and saves it.
    Picture,
    Chip,
    AllFiles,
    /// Where a click opens its diff: its row in Changes, and the chip of an edit.
    Changed,
    Tab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileIs {
    /// In the worktree, as far as what shows it says.
    File,
    Folder,
    /// Only its path and its diff are left.
    Deleted,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    OpenDiff,
    Open,
    ShowInAllFiles,
    AddToPrompt,
    CopyPath,
    /// From the disk's root.
    CopyFullPath,
    ShowInFolder,
    OpenInDefaultApp,
    CloseTab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMenu {
    pub place: FilePlace,
    pub is: FileIs,
    /// Whether the workspace is on this computer. Its file manager and its apps reach no other's files.
    pub here: bool,
}

impl FileMenu {
    pub fn rows(self, menu: Menu, act: impl Fn(FileAction, &mut Window, &mut App) + 'static) -> Menu {
        let act = Rc::new(act);
        let mut groups = self.groups().into_iter().filter(|group| !group.is_empty());
        let add = |menu: Menu, group: Vec<FileAction>| {
            group.into_iter().fold(menu, |menu, action| {
                let act = act.clone();
                menu.row(action.row().on_choose(move |window, cx| act(action, window, cx)))
            })
        };
        let first = groups.next().unwrap_or_default();
        groups.fold(add(menu, first), |menu, group| add(menu.separator(), group))
    }

    /// The first does what a click does, except on a tab, whose file is already open, and a folder's row, which a click
    /// opens in place.
    fn groups(self) -> [Vec<FileAction>; 4] {
        use FileAction::{
            AddToPrompt, CloseTab, CopyFullPath, CopyPath, Open, OpenDiff, OpenInDefaultApp, ShowInAllFiles,
            ShowInFolder,
        };
        let Self { place, is, here } = self;
        if place == FilePlace::Picture {
            return [vec![Open, CopyPath], vec![], vec![], vec![]];
        }
        let is_file = matches!(is, FileIs::File | FileIs::Outside);
        let listed = matches!(is, FileIs::File | FileIs::Folder);
        let given = |rows: &[(FileAction, bool)]| {
            rows.iter().filter(|(_, offered)| *offered).map(|(action, _)| *action).collect::<Vec<_>>()
        };
        [
            given(&[
                (OpenDiff, place == FilePlace::Changed && is != FileIs::Folder),
                (Open, is_file && place != FilePlace::Tab),
                (ShowInAllFiles, listed && place != FilePlace::AllFiles),
                (AddToPrompt, true),
            ]),
            given(&[(CopyPath, true), (CopyFullPath, is != FileIs::Outside)]),
            given(&[(ShowInFolder, here && is != FileIs::Deleted), (OpenInDefaultApp, here && is_file)]),
            given(&[(CloseTab, place == FilePlace::Tab)]),
        ]
    }
}

impl FileAction {
    fn row(self) -> MenuRow {
        match self {
            Self::OpenDiff => menu_row("Open diff").icon(IconName::FilePen),
            Self::Open => menu_row("Open file").icon(IconName::FileText),
            Self::ShowInAllFiles => menu_row("Show in All files").icon(IconName::ListTree),
            Self::AddToPrompt => menu_row("Add to prompt").icon(IconName::MessageSquarePlus),
            Self::CopyPath => menu_row("Copy path").icon(IconName::Copy).copies(),
            Self::CopyFullPath => menu_row("Copy full path").icon(IconName::Copy).copies(),
            Self::ShowInFolder => menu_row(SHOW_IN_FOLDER).icon(IconName::FolderOpen),
            Self::OpenInDefaultApp => menu_row("Open in default app").icon(IconName::AppWindow),
            Self::CloseTab => menu_row("Close tab").icon(IconName::Close).removes(),
        }
    }
}

const SHOW_IN_FOLDER: &str = if cfg!(target_os = "windows") {
    "Show in File Explorer"
} else if cfg!(target_os = "linux") {
    "Show in file manager"
} else {
    "Show in Finder"
};
