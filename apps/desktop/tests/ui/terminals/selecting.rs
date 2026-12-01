//! What's selected and copied is the app's own, from client-core's copy of what the terminal shows, so these open on a
//! fake hub's terminal, whose screen never changes.

use client_core::fake_hub::World;
use desktop::workspace_pane::Showing;
use gpui_kit::component::input::SelectAll;
use gpui_kit::test::{ClickOptions, TestWindowExt as _};
use gpui_kit::{AppContext as _, ClipboardItem, Pixels, Point, SharedString, TestAppContext, point, px};
use protocol::model::{SessionStatus, WorkspaceStatus};
use protocol::terminal::TerminalSize;

use super::{rows, showing};
use crate::support::{Cells, FakeHub, Ui, in_window};

const SHOWS: &[u8] = b"$ cat notes\r\ncopied\r\ndoubled word\r\neverything\r\n$ ";

/// A fake hub doesn't let the view change it.
const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 8 };

/// What the clipboard holds before each way, so what one way copied doesn't count for the next.
const NOTHING_YET: &str = "nothing copied yet";

pub(super) fn with_a_made_up_terminal(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let tab = SharedString::from(format!("terminal-{}", world.terminal(&workspace, SIZE, SHOWS)));
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the terminal's tab", |ui| ui.has(tab.clone()));

    ui.click(tab);

    ui.wait("what the terminal shows", |ui| {
        ui.has(terminal_view::SHOWN_ID) && rows(ui).iter().any(|row| row.trim_end() == "everything")
    });
    (fake, ui)
}

fn row_of(ui: &Ui<'_>, text: &str) -> u16 {
    u16::try_from(rows(ui).iter().position(|row| row.trim_end() == text).unwrap()).unwrap()
}

fn place(ui: &mut Ui<'_>, along: f32, row: u16) -> Point<Pixels> {
    ui.frame();
    let terminal = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.terminal()).unwrap();
    let cell = ui.cx.read_entity(&terminal, |t, _| t.cell_size());
    ui.cx.update_window(ui.handle, |_, window, _| in_window(window, cell, Cells { along, row })).unwrap()
}

fn grid_origin(ui: &mut Ui<'_>) -> Point<Pixels> {
    ui.cx.update_window(ui.handle, |_, window, _| window.find(terminal_view::SHOWN_ID).bounds().origin).unwrap()
}

fn drag(ui: &mut Ui<'_>, from: Point<Pixels>, to: Point<Pixels>) {
    ui.cx.update_window(ui.handle, |_, window, cx| window.drag(from, to, cx)).unwrap();
}

fn clipboard(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_from_clipboard().and_then(|item| item.text())
}

const COPY: &str = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-shift-c" };

/// Off the Mac, a terminal has Ctrl-Shift-A for Select All, as it has Ctrl-Shift-C for Copy.
const SELECT_ALL: &str = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-shift-a" };

#[derive(Clone, Copy, Debug)]
enum Copying {
    /// A cell at either end is taken in only once the drag covers the point six tenths of the way across it, as in
    /// Ghostty.
    ADragForTheCopyKey,
    ADoubleClick,
    /// The app gives the terminal focus back as soon as nothing has it, so it's asked directly.
    ThePanesCopyWhereverFocusIs,
    TheEditMenusSelectAll,
    /// A drag goes on wherever the pointer goes once it has started on the grid.
    ADragPastTheGridsEdge,
    TheSelectAllKey,
}

impl Copying {
    fn select(self, ui: &mut Ui<'_>) {
        match self {
            Copying::ADragForTheCopyKey | Copying::ThePanesCopyWhereverFocusIs => {
                let row = row_of(ui, "copied");
                let (from, to) = (place(ui, 0.1, row), place(ui, 5.9, row));
                drag(ui, from, to);
            }
            Copying::ADoubleClick => {
                // With another word after it, so selecting the line would copy more.
                let on_it = place(ui, 3.5, row_of(ui, "doubled word")) - grid_origin(ui);
                let twice = ClickOptions::new().with_offset(on_it).with_count(2);
                let click = |_, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                    window.click_with_options(terminal_view::SHOWN_ID, twice, cx);
                };
                ui.cx.update_window(ui.handle, click).unwrap();
            }
            Copying::TheEditMenusSelectAll => crate::menus::choose(ui, "Edit", "Select All"),
            Copying::ADragPastTheGridsEdge => {
                let from = place(ui, 5.9, row_of(ui, "copied"));
                let above = grid_origin(ui) - point(px(0.), px(30.));
                drag(ui, from, above);
            }
            Copying::TheSelectAllKey => ui.press(SELECT_ALL),
        }
    }

    fn copy(self, ui: &mut Ui<'_>) {
        match self {
            Copying::ADragForTheCopyKey | Copying::TheSelectAllKey => ui.press(COPY),
            Copying::ADoubleClick | Copying::TheEditMenusSelectAll | Copying::ADragPastTheGridsEdge => {
                crate::menus::choose(ui, "Edit", "Copy");
            }
            Copying::ThePanesCopyWhereverFocusIs => {
                let pane = ui.pane().unwrap();
                ui.cx
                    .update_window(ui.handle, |_, window, cx| pane.update(cx, |p, cx| p.copy_showing(window, cx)))
                    .unwrap();
            }
        }
    }

    fn copied(self, copied: &str, first: &str) -> bool {
        match self {
            Copying::ADragForTheCopyKey | Copying::ThePanesCopyWhereverFocusIs => copied == "copied",
            Copying::ADoubleClick => copied == "doubled",
            Copying::TheEditMenusSelectAll | Copying::TheSelectAllKey => {
                copied.lines().any(|line| line == "everything")
            }
            Copying::ADragPastTheGridsEdge => copied.starts_with(first) && copied.ends_with("\ncopied"),
        }
    }
}

/// What's selected in a terminal is what's copied, each way of selecting tried in an order in which what the way before
/// left selected isn't what this one copies.
#[gpui_kit::test]
fn what_is_selected_in_a_terminal_is_what_is_copied(cx: &mut TestAppContext) {
    let (_fake, mut ui) = with_a_made_up_terminal(cx);
    let first = rows(&ui)[0].trim_end().to_owned();
    let ways = [
        Copying::ADragForTheCopyKey,
        Copying::ADoubleClick,
        Copying::ThePanesCopyWhereverFocusIs,
        Copying::TheEditMenusSelectAll,
        Copying::ADragPastTheGridsEdge,
        Copying::TheSelectAllKey,
    ];

    for way in ways {
        ui.cx.write_to_clipboard(ClipboardItem::new_string(NOTHING_YET.to_owned()));

        way.select(&mut ui);
        way.copy(&mut ui);

        ui.wait(&format!("{way:?}: what was selected on the clipboard"), |ui| {
            clipboard(ui).is_some_and(|copied| way.copied(&copied, &first))
        });
    }
    let select_all = crate::menus::bound_where_focus_is(&mut ui, SELECT_ALL);
    assert!(select_all.is_some_and(|bound| bound.partial_eq(&SelectAll)), "{SELECT_ALL} is the terminal's");
    let archived = ui.view().records().workspaces().iter().any(|w| w.status != WorkspaceStatus::Ready);
    assert!(!archived && ui.asked().is_none(), "the workspace is left as it was");
    assert_eq!(showing(&ui), Showing::Terminal);
}
