#![cfg(test)]

use std::path::PathBuf;
use std::time::Duration;

use desktop::app::{AppView, HubSource};
use desktop::pull_request::Lookup;
use desktop::updates::{Kind, Problem};
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, ClipboardEntry, ClipboardItem, Entity, ExternalPaths, HeadlessAppContext, Image, ImageFormat,
    InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ScrollDelta, point, px,
};
use look::Region;
use protocol::model::Seq;
use test_hub::TestHub;

use super::super::steps::{Step, Target};
use crate::support::{Cells, first_labelled_in, in_window, menu_item, sidebar_loaded};

/// Long enough for the app to load a screen from a hub on the same machine, many times over.
pub(super) const TIMEOUT: Duration = Duration::from_secs(20);
/// A tooltip, or the update card's details, shows once the pointer has rested on it for half a second.
const LONGER_THAN_A_TOOLTIP_WAITS: Duration = Duration::from_secs(1);
/// It has no hover effect. It isn't drawn while what a check for updates says is in its place, so a screen with
/// one can't [`Step::Open`] a line or [`Step::MoveAway`].
const AWAY: &str = "version";

pub(super) struct Driver {
    pub(super) cx: HeadlessAppContext,
    pub(super) handle: AnyWindowHandle,
    pub(super) view: Entity<AppView>,
    /// A folder for files it pastes and the made-up models dictation is given.
    pub(super) dir: PathBuf,
    /// It shares with the app's own copy whether someone stopped it.
    pub(super) hub: HubSource,
    /// Keeps the live in-memory hub alive until the app's window has closed.
    pub(super) live_hub: Option<TestHub>,
}

/// It holds only the agent's own events, so how many there are isn't the session's last `seq`.
fn chat_loaded(pane: &WorkspacePane, cx: &App) -> bool {
    let empty = pane.session().is_none_or(|s| s.last_seq == Seq::default());
    pane.transcript().is_some_and(|t| {
        let t = t.read(cx);
        t.loaded_events() == t.row_count() && (empty || t.row_count() > 0)
    })
}

impl Driver {
    fn select(&mut self, name: &str) {
        let view = self.view.clone();
        self.cx.update(|cx| {
            view.update(cx, |v, cx| {
                let id = v
                    .records()
                    .workspaces()
                    .iter()
                    .find(|w| w.name == name)
                    .unwrap_or_else(|| panic!("workspace {name:?} is missing from the gallery hub's records"))
                    .id
                    .clone();
                v.select(id, cx);
            });
        });
        self.wait("the chat, the sidebar of changes and the pull request to load", |view, cx| {
            selected_pane(view).is_some_and(|pane| {
                let pane = pane.read(cx);
                chat_loaded(pane, cx) && sidebar_loaded(pane, cx) && pane.pull_request() != Lookup::Looking
            })
        });
    }

    #[expect(clippy::too_many_lines, reason = "one call per step in the gallery")]
    pub(super) fn step(&mut self, step: &Step) {
        match step {
            Step::WindowWidth(width) => self.set_width(*width),
            Step::LeftSidebarWidth(width) => self.drag_left_edge(*width),
            Step::Select(name) => self.select(name),
            Step::OpenFile(path) => self.open_file(path),
            Step::AllFiles => self.all_files(),
            Step::ViewFile(path) => self.view_file(path),
            Step::WaitFor(id) => self.wait_for(&gpui_kit::SharedString::from(*id).into()),
            Step::ScrollToTheEnd(id) => self.scroll_to_the_end(id),
            Step::WheelDown(id, down) => self.wheel_down(id, *down),
            Step::StartComment(line) => self.start_comment(*line),
            Step::Click(id) => self.click(*id),
            Step::PickFolder(name) => self.pick_folder(name),
            Step::FollowFile(path) => self.click(crate::file_links::chip(path)),
            Step::ChangeHub(change) => change(self.live_hub.as_ref().expect("a screen on a hub")),
            Step::ProposalRevised(revise) => self.proposal_revised(*revise),
            Step::MoveAway => self.move_away(),
            Step::HoverTab(position) => self.hover_tab(*position),
            Step::Point(id) => self.point(*id),
            Step::Drag(id, down) => self.drag(id, *down),
            Step::Type(text) => self.enter_text(text),
            Step::WaitOutTyping => self.cx.advance_clock(client_core::add_project::SEARCH_PAUSE),
            Step::OnAPairedHub => self.on_a_paired_hub(),
            Step::Press(keys) => self.press(keys),
            Step::Hover { on, shows } => self.hover(*on, shows),
            Step::Dictate { with, said, shows } => self.dictate(with, said, shows),
            Step::StallDictationDownload => self.stall_dictation_download(),
            Step::DictationModelHere => self.dictation_model_here(),
            Step::Microphones(names) => self.microphones(names),
            Step::KeepRecordings { taking_bytes } => self.keep_recordings(*taking_bytes),
            Step::FailDictationDownload => self.fail_dictation_download(),
            Step::ConversationReady => self.conversation_ready(),
            Step::SpeechReadySilently => self.speech_ready_silently(),
            Step::StallVoiceDownload => self.stall_voice_download(),
            Step::FailVoiceDownload => self.fail_voice_download(),
            Step::PasteImage(image) => self.paste(ClipboardItem::from(Image::from_bytes(ImageFormat::Png, image()))),
            Step::PasteFile(name, text) => self.paste_file(name, text),
            Step::AskToFinish => self.ask_to_finish(),
            Step::RightClick(id) => self.right_click(id),
            Step::ClickItem(label) => self.click_item(label),
            Step::PointItem(label) => self.point_item(label),
            Step::UpdateReady(version) => self.cx.update(|cx| desktop::updates::show_ready(version, cx)),
            Step::UpdateProblem(kind, detail) => self.show_problem(*kind, detail),
            Step::UpdateChecking => self.cx.update(desktop::updates::show_checking),
            Step::UpdateDownload(step) => self.cx.update(|cx| desktop::updates::show_download(*step, cx)),
            Step::UpToDate => self.cx.update(desktop::updates::show_up_to_date),
            Step::AcrossABreak(older) => self.across_a_break(older()),
            Step::HubStopped => self.stop_the_hub(),
            Step::ServiceStopped => self.stop_the_service(),
            Step::NoKey(detail) => self.without_a_key(detail),
            Step::About => self.cx.update(|cx| cx.dispatch_action(&desktop::About)),
            Step::OpenSettings => self.open_settings(),
            Step::Permissions(standings) => self.permissions(standings),
            Step::Open(label) => self.open(label),
            Step::Find(query) => self.find_text(query),
            Step::FileChanged(path, text) => self.file_changed(path, &text()),
            Step::FileReadOnly(path) => self.file_read_only(path),
            Step::SelectInTerminal { from, to } => self.select_in_terminal(*from, *to),
            Step::OpenSetupLog => self.open_setup_log(),
            Step::OpenBuildActions => self.open_build_actions(),
            Step::OpenProvider(label) => self.open_provider(label),
            Step::SavedHubs(_) | Step::Checkout(_) | Step::ClientSeven => {}
        }
    }

    fn pick_folder(&mut self, name: &str) {
        let path = self.dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        self.cx
            .update_window(self.handle, |_, window, cx| {
                self.view.update(cx, |view, cx| view.picked_project_folder(&path, window, cx));
            })
            .unwrap();
    }

    fn ask_to_finish(&mut self) {
        self.click("finish-update");
        self.wait("the question", |view, _| view.update_question.is_some());
    }

    fn file_read_only(&self, path: &str) {
        self.live_hub.as_ref().expect("a screen on a hub").update_all_files(|f| {
            f.worktree_texts.make_read_only(path);
        });
    }

    fn open_settings(&mut self) {
        let open = Box::new(desktop::OpenSettings);
        self.cx.update_window(self.handle, |_, window, cx| window.dispatch_action(open, cx)).unwrap();
    }

    pub(super) fn enter_text(&mut self, text: &str) {
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.input(text, cx)).unwrap();
    }

    fn open_setup_log(&mut self) {
        self.update_pane(WorkspacePane::toggle_setup_log);
        self.wait("the setup log to load", |view, cx| {
            selected_pane(view).is_some_and(|pane| pane.read(cx).setup_log.as_ref().is_some_and(|t| !t.is_empty()))
        });
    }

    pub(super) fn press(&mut self, keys: &str) {
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.press(keys, cx)).unwrap();
    }

    fn scroll_to_the_end(&mut self, id: &'static str) {
        self.frame();
        let down = ScrollDelta::Pixels(point(px(0.0), px(-10_000.0)));
        self.cx.update_window(self.handle, |_, window, cx| window.scroll(id, down, cx)).unwrap();
    }

    fn wheel_down(&mut self, id: &'static str, down: Pixels) {
        let id = gpui_kit::ElementId::from(gpui_kit::SharedString::from(id));
        self.wait_for(&id);
        let delta = ScrollDelta::Pixels(point(px(0.0), -down));
        self.cx.update_window(self.handle, |_, window, cx| window.scroll(id, delta, cx)).unwrap();
    }

    pub(super) fn show_problem(&mut self, kind: Kind, detail: &str) {
        let problem = Problem { kind, detail: detail.to_string() };
        self.cx.update(|cx| desktop::updates::show_problem(problem, cx));
    }

    pub(super) fn hover_tab(&mut self, position: usize) {
        self.frame();
        let view = self.view.clone();
        let chat = self.cx.update(|cx| {
            let pane = selected_pane(view.read(cx)).unwrap();
            let open: Vec<_> = pane.read(cx).sessions().iter().filter(|s| s.closed_at_ms.is_none()).collect();
            open[position].id.clone()
        });
        self.point(format!("chat-{chat}"));
    }

    pub(super) fn point(&mut self, id: impl Into<gpui_kit::SharedString>) {
        let id = gpui_kit::ElementId::from(id.into());
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.hover(id, cx)).unwrap();
    }

    fn drag_left_edge(&mut self, width: Pixels) {
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let from = window.find("left-sidebar-edge").bounds().center();
                window.drag(from, point(width, from.y), cx);
            })
            .unwrap();
        self.move_away();
    }

    /// Moves the pointer a little way down to start the drag, as GPUI waits for, without letting go.
    pub(super) fn drag(&mut self, id: &'static str, down: Pixels) {
        let id = gpui_kit::ElementId::from(gpui_kit::SharedString::from(id));
        self.wait_for(&id);
        let from = self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds().center()).unwrap();
        let started = from + point(px(0.0), px(4.0));
        let press = MouseDownEvent { button: MouseButton::Left, position: from, click_count: 1, ..Default::default() };
        let held =
            |position| MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), ..Default::default() };
        let events = [press.to_platform_input(), held(started).to_platform_input()];
        for event in events.into_iter().chain([held(from + point(px(0.0), down)).to_platform_input()]) {
            self.cx.update_window(self.handle, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.frame();
        }
    }

    fn select_in_terminal(&mut self, from: Cells, to: Cells) {
        self.frame();
        let in_front = |view: &AppView, cx: &App| selected_pane(view).and_then(|pane| pane.read(cx).terminal());
        let terminal = self.cx.update(|cx| in_front(self.view.read(cx), cx)).expect("a terminal in front");
        let cell = self.cx.update(|cx| terminal.read(cx).cell_size());
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let (from, to) = (in_window(window, cell, from), in_window(window, cell, to));
                window.drag(from, to, cx);
            })
            .unwrap();
        self.wait("the selection to show", |view, cx| {
            in_front(view, cx).is_some_and(|terminal| terminal.read(cx).shows_a_selection())
        });
    }

    pub(super) fn right_click(&mut self, id: &'static str) {
        let id = gpui_kit::ElementId::from(gpui_kit::SharedString::from(id));
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.right_click(id, cx)).unwrap();
        // The menu opens on the next frame.
        self.frame();
    }

    pub(super) fn click_item(&mut self, label: &str) {
        self.frame();
        let id = self.cx.update_window(self.handle, |_, window, _| menu_item(window, label)).unwrap();
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }

    pub(super) fn point_item(&mut self, label: &str) {
        self.frame();
        let id = self.cx.update_window(self.handle, |_, window, _| menu_item(window, label)).unwrap();
        self.cx.update_window(self.handle, |_, window, cx| window.hover(id, cx)).unwrap();
    }

    pub(super) fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let id = id.into();
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }

    /// Something drawn from what's still loading, such as an image or a chip the hub has yet to describe, can't be
    /// clicked or pointed at until it's there, nor while a chip arriving beside it could move it.
    pub(super) fn wait_for(&mut self, id: &gpui_kit::ElementId) {
        self.references_said();
        self.until(&format!("{id:?} to be drawn"), |d| {
            let found = id.clone();
            d.cx.update_window(d.handle, |_, window, _| window.try_find(found).is_some()).unwrap()
        });
    }

    /// Waits for the new-workspace dialog, while it's open, or else the composer showing, to have one more file.
    pub(super) fn paste(&mut self, item: ClipboardItem) {
        let dialog = self.cx.update_window(self.handle, |_, window, cx| look::dialog_open(window, cx)).unwrap();
        let view = self.view.clone();
        let had = self.cx.update(|cx| attached(view.read(cx), dialog, cx));
        self.cx.update(|cx| cx.write_to_clipboard(item));
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.press("secondary-v", cx)).unwrap();
        self.wait("the paste to be taken", |view, cx| attached(view, dialog, cx) > had);
    }

    /// Pastes a file named `name` that holds `text`, as copying a file in Finder and pasting it does.
    pub(super) fn paste_file(&mut self, name: &str, text: &str) {
        let path = self.dir.join(name);
        std::fs::write(&path, text).unwrap();
        let copied = ExternalPaths(vec![path].into());
        self.paste(ClipboardItem::from(ClipboardEntry::ExternalPaths(copied)));
    }

    fn permissions(&mut self, standings: &[(desktop::Permission, desktop::Standing)]) {
        self.cx.update(|cx| {
            for &(permission, standing) in standings {
                desktop::set_permission(permission, standing, cx);
            }
            desktop::read_permissions(cx);
        });
    }

    pub(super) fn move_away(&mut self) {
        self.cx.update_window(self.handle, |_, window, cx| window.hover(AWAY, cx)).unwrap();
    }

    pub(super) fn find(&mut self, target: Target) -> gpui_kit::ElementId {
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| id_in(window, target)).unwrap()
    }

    pub(super) fn update_pane(
        &mut self,
        change: impl FnOnce(&mut WorkspacePane, &mut gpui_kit::Context<WorkspacePane>),
    ) {
        let view = self.view.clone();
        self.cx.update(|cx| {
            let pane = selected_pane(view.read(cx)).unwrap();
            pane.update(cx, change);
        });
    }

    pub(super) fn wait(&mut self, what: &str, mut done: impl FnMut(&AppView, &App) -> bool) {
        self.until(what, |d| {
            let view = d.view.clone();
            d.cx.update(|cx| done(view.read(cx), cx))
        });
    }

    pub(super) fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        waiting::thread::until(TIMEOUT, format!("timed out waiting for {what}"), || {
            self.frame();
            done(self)
        });
    }

    pub(super) fn hover(&mut self, on: Target, shows: &'static str) {
        let on = self.find(on);
        self.wait_for(&on);
        self.cx.update_window(self.handle, |_, window, cx| window.hover(on, cx)).unwrap();
        // The app's clock only moves when told to, and a tooltip waits for it.
        self.cx.run_until_parked();
        self.cx.advance_clock(LONGER_THAN_A_TOOLTIP_WAITS);
        self.until(shows, |d| d.cx.update_window(d.handle, |_, window, _| window.try_find(shows).is_some()).unwrap());
    }

    pub(super) fn frame(&mut self) {
        self.cx.run_until_parked();
        self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx)).expect("draw the gallery frame");
        self.cx.run_until_parked();
    }
}

/// A line found by its label is the first the chat shows with it, rather than anything outside the chat, such as the
/// sidebar's `Search`.
pub(super) fn id_in(window: &gpui_kit::Window, target: Target) -> gpui_kit::ElementId {
    match target {
        Target::Id(id) => gpui_kit::SharedString::from(id).into(),
        Target::Label(label) => first_labelled_in(window, Region::Transcript, label)
            .unwrap_or_else(|| panic!("the chat shows nothing labelled {label}"))
            .path()
            .last()
            .unwrap()
            .clone(),
    }
}

fn attached(view: &AppView, dialog: bool, cx: &App) -> usize {
    if dialog {
        return view.new_workspace.as_ref().map_or(0, |dialog| dialog.read(cx).attached_names().len());
    }
    selected_pane(view).map_or(0, |pane| pane.read(cx).attached_names().len())
}

pub(super) fn selected_pane(view: &AppView) -> Option<Entity<WorkspacePane>> {
    view.selected().and_then(|id| view.panes.get(id).cloned())
}
