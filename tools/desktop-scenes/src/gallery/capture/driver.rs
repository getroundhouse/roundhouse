use std::path::PathBuf;
use std::time::Duration;

use desktop::app::{AppView, HubSource};
use desktop::pull_request::Lookup;
use desktop::updates::{Kind, Problem};
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, ClipboardEntry, ClipboardItem, Entity, ExternalPaths, HeadlessAppContext, Image, ImageFormat,
    Pixels, ScrollDelta, point, px,
};
use look::Region;
use test_hub::TestHub;

use super::super::steps::{Step, Target};
use crate::support::{first_labelled_in, sidebar_loaded};

/// Long enough for the app to load a screen from a hub on the same machine, many times over.
pub(super) const TIMEOUT: Duration = Duration::from_secs(20);
/// A tooltip, or the update card's details, shows once the pointer has rested on it for half a second.
const LONGER_THAN_A_TOOLTIP_WAITS: Duration = Duration::from_secs(1);
/// The middle of the footer is clear of the version shortcut and the buttons.
const AWAY: &str = "build-line";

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
    /// Keeps the scene's client runtime alive until the driver drops.
    pub(super) _runtime: client_dial::ClientRuntime,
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
                let ready = pane.transcript().is_some_and(|t| {
                    let chat = t.read(cx);
                    chat.window_ready() && chat.log().outline_ready()
                });
                ready && sidebar_loaded(pane, cx) && pane.pull_request() != Lookup::Looking
            })
        });
    }

    #[expect(clippy::too_many_lines, reason = "one call per step in the gallery")]
    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    pub(super) fn step(&mut self, step: &Step) {
        match step {
            Step::WindowWidth(width) => self.set_width(*width),
            Step::LeftSidebarWidth(width) => self.drag_left_edge(*width),
            Step::Select(name) => self.select(name),
            Step::OpenFile(path) => self.open_file(path),
            Step::AllFiles => self.all_files(),
            Step::ViewFile(path) => self.view_file(path),
            Step::FileShown(path) => self.file_shown(path),
            Step::WaitFor(id) => self.wait_for(&gpui_kit::SharedString::from(*id).into()),
            Step::ScrollToTheEnd(id) => self.scroll_to_the_end(id),
            Step::WheelDown(id, down) => self.wheel_down(id, *down),
            Step::StartComment(line) => self.start_comment(*line),
            Step::SelectSource(lines) => self.select_source(lines.clone()),
            Step::CommentLines { from, to, dragging } => self.comment_lines(*from, *to, *dragging),
            Step::Click(id) => self.click(*id),
            Step::AddProject => {
                self.click("sidebar-add");
                self.click_item("Add project");
            }
            Step::PickFolder(name) => self.pick_folder(name),
            Step::FollowFile(path) => self.click(crate::support::chip(path)),
            Step::ChangeHub(change) => change(self.live_hub.as_ref().expect("a screen on a hub")),
            Step::ProposalRevised(revise) => self.proposal_revised(*revise),
            Step::MoveAway => self.move_away(),
            Step::HoverTab(position) => self.hover_tab(*position),
            Step::Point(id) => self.point(*id),
            Step::Drag(id, down) => self.drag(id, *down),
            Step::Type(text) => self.enter_text(text),
            Step::FinishLift => self.cx.advance_clock(look::motion::LIFT),
            Step::WaitOutTyping => self.cx.advance_clock(client_core::add_project::SEARCH_PAUSE),
            Step::OnAPairedHub(name) => self.on_a_paired_hub(name),
            Step::Project(update) => {
                self.cx
                    .update_window(self.handle, |_, window, cx| {
                        self.view.update(cx, |view, cx| view.prepare_project_dialog(*update, window, cx));
                    })
                    .expect("a project dialog");
            }
            Step::CloneFolder { managed, path } => {
                let settings = protocol::model::CloneSettings { managed: *managed, folder: Some((*path).into()) };
                self.cx.update(|cx| self.view.update(cx, |view, cx| view.project_clone_folder(settings, cx)));
            }
            Step::RestPointer(id) => {
                self.point(*id);
                self.cx.advance_clock(LONGER_THAN_A_TOOLTIP_WAITS);
            }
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
            Step::UpdateChannel(channel, ahead) => self.cx.update(|cx| {
                let checked = std::time::UNIX_EPOCH + Duration::from_millis(test_hub::NOW_MS.unsigned_abs() - 120_000);
                desktop::updates::show_channel(*channel, *ahead, Some(checked), cx);
            }),
            Step::KeepInMenuBar => self.cx.update(desktop::menu_bar::keep_running_without_an_item),
            Step::Quit => self.cx.update(|cx| self.view.update(cx, AppView::quit)),
            Step::QuitFromMenuBar => {
                use desktop::menu_bar::{Choice, Entry, shown, use_the_item};
                self.cx.update(|cx| use_the_item(None, cx));
                self.wait("the app's hub in the menu", |_, cx| {
                    shown(cx).iter().any(|item| matches!(item, Entry::Does(Choice::Stop, _)))
                });
                self.cx.update(|cx| use_the_item(Some(Choice::Quit), cx));
            }
            Step::PreparingRestart => self.cx.update(|cx| {
                self.view.update(cx, |view, cx| {
                    view.quitting = desktop::app::Quitting::Restarting;
                    cx.notify();
                });
            }),
            Step::Connecting(stage, installed) => {
                self.cx.update(|cx| {
                    self.view.update(cx, |view, cx| view.show_connecting_stage(*stage, *installed, cx));
                });
                self.cx.advance_clock(std::time::Duration::from_secs(1));
            }
            Step::HubUpdated(percent, installed) => self.cx.update(|cx| {
                self.view.update(cx, |view, cx| view.show_hub_updated(*percent, *installed, cx));
            }),
            Step::HubDidntStart(why) => self.didnt_start(why()),
            Step::Offline => self.unreachable(),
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
            Step::SavedHubs(_) | Step::Checkout(_) => {}
        }
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    fn file_read_only(&self, path: &str) {
        self.live_hub.as_ref().expect("a screen on a hub").update_all_files(|f| {
            f.worktree_texts.make_read_only(path);
        });
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn open_settings(&mut self) {
        let open = Box::new(desktop::OpenSettings);
        self.cx.update_window(self.handle, |_, window, cx| window.dispatch_action(open, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn press(&mut self, keys: &str) {
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.press(keys, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn scroll_to_the_end(&mut self, id: &'static str) {
        self.frame();
        let down = ScrollDelta::Pixels(point(px(0.0), px(-10_000.0)));
        self.cx.update_window(self.handle, |_, window, cx| window.scroll(id, down, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    /// Something drawn from what's still loading, such as an image or a chip the hub has yet to describe, can't be
    /// clicked or pointed at until it's there, nor while a chip arriving beside it could move it.
    pub(super) fn wait_for(&mut self, id: &gpui_kit::ElementId) {
        self.references_said();
        self.until(&format!("{id:?} to be drawn"), |window, _| window.try_find(id.clone()).is_some());
    }

    /// Waits for the New workspace pane, while it's open, or else the composer showing, to have one more file.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn paste(&mut self, item: ClipboardItem) {
        let draft =
            self.cx.update_window(self.handle, |_, window, _| window.try_find("new-workspace").is_some()).unwrap();
        let view = self.view.clone();
        let had = self.cx.update(|cx| attached(view.read(cx), draft, cx));
        self.cx.update(|cx| cx.write_to_clipboard(item));
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.press("secondary-v", cx)).unwrap();
        self.wait("the paste to be taken", |view, cx| attached(view, draft, cx) > had);
    }

    /// Pastes a file named `name` that holds `text`, as copying a file in Finder and pasting it does.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn move_away(&mut self) {
        self.cx.update_window(self.handle, |_, window, cx| window.hover(AWAY, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn find(&mut self, target: Target) -> gpui_kit::ElementId {
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| id_in(window, target)).unwrap()
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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
        let view = self.view.clone();
        self.until(what, |_, cx| done(view.read(cx), cx));
    }

    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    pub(super) fn until(&mut self, what: &str, mut done: impl FnMut(&gpui_kit::Window, &App) -> bool) {
        waiting::thread::until(TIMEOUT, format!("timed out waiting for {what}"), || {
            self.cx.run_until_parked();
            // Ending a window update delivers pending notifications and redraws only a dirty window.
            self.cx.update_window(self.handle, |_, window, cx| done(window, cx)).expect("check the gallery window")
        });
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn hover(&mut self, on: Target, shows: &'static str) {
        let on = self.find(on);
        self.wait_for(&on);
        self.cx.update_window(self.handle, |_, window, cx| window.hover(on, cx)).unwrap();
        // The app's clock only moves when told to, and a tooltip waits for it.
        self.cx.run_until_parked();
        self.cx.advance_clock(LONGER_THAN_A_TOOLTIP_WAITS);
        self.until(shows, |window, _| window.try_find(shows).is_some());
    }

    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    pub(super) fn frame(&mut self) {
        self.cx.run_until_parked();
        self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx)).expect("draw the gallery frame");
        self.cx.run_until_parked();
    }
}

/// A line found by its label is the first the chat shows with it, rather than anything outside the chat, such as the
/// sidebar's `Search`.
#[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

fn attached(view: &AppView, draft: bool, cx: &App) -> usize {
    if draft {
        return view.new_workspace.as_ref().map_or(0, |dialog| dialog.read(cx).attached_names().len());
    }
    selected_pane(view).map_or(0, |pane| pane.read(cx).attached_names().len())
}

pub(super) fn selected_pane(view: &AppView) -> Option<Entity<WorkspacePane>> {
    view.selected().and_then(|id| view.panes.get(id).cloned())
}
