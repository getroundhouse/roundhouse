//! Select and copy through the app on an in-memory hub's terminal.

use desktop::workspace_pane::Showing;
use gpui_kit::component::input::SelectAll;
use gpui_kit::test::{ClickOptions, TestWindowExt as _};
use gpui_kit::{AppContext as _, ClipboardItem, Pixels, Point, SharedString, TestAppContext, point, px};
use protocol::model::WorkspaceStatus;
use protocol::terminal::{
    MOST_TEXT_BYTES, RowJson, RowNumber, RowRun, Span, TerminalPicture, TerminalRow, TerminalSize,
};
use protocol::worker::terminals::TerminalText;
use test_hub::{TestHub, Turn, WorkerAnswer};
use tokio::sync::oneshot;

use super::{rows, showing};
use crate::support::{Cells, Ui, direct_source, in_window};

const SHOWS: &[u8] = b"$ cat notes\r\ncopied\r\ndoubled word\r\neverything\r\n$ ";

/// Kept at its seeded size so the screen stays fixed.
const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 8 };

/// What the clipboard holds before each way, so what one way copied doesn't count for the next.
const NOTHING_YET: &str = "nothing copied yet";

pub(super) fn with_a_made_up_terminal(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    hub.keep_terminal_sizes();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, Turn::Idle, Vec::new());
    let tab = SharedString::from(format!("terminal-{}", hub.terminal(&workspace, SIZE, SHOWS)));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the terminal's tab", |ui| ui.has(tab.clone()));

    ui.click(tab);

    ui.wait("what the terminal shows", |ui| {
        ui.has(terminal_view::SHOWN_ID) && rows(ui).iter().any(|row| row.trim_end() == "everything")
    });
    (hub, ui)
}

#[gpui_kit::test]
fn opening_a_terminal_before_the_chat_list_arrives_keeps_it_in_front(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let tab = SharedString::from(format!("terminal-{}", hub.terminal(&workspace, SIZE, SHOWS)));
    let chats = hub.wire().hold_seven_requests("Chats.list");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the terminal's tab", |ui| ui.has(tab.clone()) && chats.held() == 1);
    ui.click(tab);
    ui.wait("the terminal", |ui| ui.has(terminal_view::SHOWN_ID));

    chats.let_go();
    ui.wait("the chat tab", |ui| ui.open_chats().contains(&chat));
    assert_eq!(showing(&ui), Showing::Terminal);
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
                ui.drag(from, to);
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
                let above = grid_origin(ui) - point(px(0.0), px(30.0));
                ui.drag(from, above);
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

#[gpui_kit::test]
fn terminal_copy_reaches_the_clipboard_after_the_first_page_scrolls_away(cx: &mut TestAppContext) {
    const LINES: u64 = 1_000;
    let hub = TestHub::new();
    hub.keep_terminal_sizes();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    hub.chat(&workspace, Turn::Idle, Vec::new());
    let line = "x".repeat(70);
    let output = format!("{line}\r\n").repeat(usize::try_from(LINES).unwrap()) + "end";
    let expected = output.replace('\r', "");
    assert!(expected.len() > MOST_TEXT_BYTES);
    let id = hub.terminal(&workspace, SIZE, output.as_bytes());
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    let tab = SharedString::from(format!("terminal-{id}"));
    ui.wait("the terminal's tab", |ui| ui.has(tab.clone()));
    ui.click(tab);
    ui.wait("the end of the selected output", |ui| rows(ui).last().is_some_and(|row| row == "end"));

    // Ghostty supplies both pages. The second is held until the view sees its first row leave the hub's copy.
    let worker = hub.connected_worker(&workspace);
    let (waiting, second) = flume::unbounded();
    worker.on(move |asked: &TerminalText| {
        if asked.range.from.row == RowNumber::new(0) {
            return None;
        }
        let (release, held) = oneshot::channel();
        waiting.send((asked.clone(), release)).unwrap();
        Some(WorkerAnswer::Hold(held))
    });
    ui.cx.write_to_clipboard(ClipboardItem::new_string(NOTHING_YET.to_owned()));
    ui.press(SELECT_ALL);
    ui.press(COPY);
    let mut held = None;
    ui.wait("the second page of the text", |_| {
        held = second.try_recv().ok();
        held.is_some()
    });
    let (asked, release) = held.unwrap();

    let first = asked.range.from.row;
    let top = first.plus(LINES + 1 - u64::from(SIZE.rows));
    let spans = vec![Span { text: "new output".into(), ..Span::default() }];
    let row = RowJson::new(&TerminalRow { spans, ..TerminalRow::default() }).unwrap();
    let picture = TerminalPicture {
        numbering: asked.numbering,
        size: SIZE,
        top,
        first,
        rows: vec![RowRun { from: top, rows: vec![row; usize::from(SIZE.rows)] }],
        kept_from: top,
        whole: true,
        fresh: false,
        cursor: None,
        state: None,
    };
    worker.show_terminal_picture(&id, picture).unwrap();
    ui.wait("the new output after eviction", |ui| rows(ui).last().is_some_and(|row| row == "new output"));
    assert_eq!(clipboard(&ui).as_deref(), Some(NOTHING_YET));
    release.send(()).unwrap();

    ui.wait("all the selected text on the clipboard", |ui| clipboard(ui).as_deref() == Some(expected.as_str()));
}
