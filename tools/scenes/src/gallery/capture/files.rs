use std::ops::RangeInclusive;

use desktop::file_comments::LineAt;
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, MouseButton};
use protocol::model::DiffSide;

use super::{Driver, selected_pane};

impl Driver {
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn select_source(&mut self, lines: RangeInclusive<u32>) {
        self.update_pane(|pane, cx| {
            let file = pane.diff.as_ref().unwrap().viewer.read(cx);
            let rows = (*lines.start() as usize - 1)..*lines.end() as usize;
            file.lines_shown(cx).unwrap().update(cx, |viewer, cx| viewer.select_source(rows, cx));
        });
        self.frame();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn comment_lines(&mut self, from: (DiffSide, u32), to: (DiffSide, u32), dragging: bool) {
        let id = |(side, line)| {
            let name = if side == DiffSide::Old { "old" } else { "new" };
            ElementId::Name(format!("add-comment-{name}-{line}").into())
        };
        self.wait_for(&id(from));
        self.wait_for(&id(to));
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let start = window.find(id(from)).bounds().center();
                let end = window.find(id(to)).bounds().center();
                window.pointer_move(start, None, cx);
                if from != to {
                    window.pointer_down(start, MouseButton::Left, cx);
                    window.pointer_move(end, Some(MouseButton::Left), cx);
                    if !dragging {
                        window.pointer_up(end, MouseButton::Left, cx);
                    }
                }
            })
            .unwrap();
        self.frame();
    }

    pub(super) fn open_file(&mut self, path: &str) {
        self.click(format!("file-{path}"));
        self.wait("the file tab to show it", |view, cx| {
            let file = selected_pane(view).and_then(|pane| pane.read(cx).diff.as_ref().map(|d| d.file.clone()));
            // A changed image has no lines, and its comparison says when it's ready.
            file.is_some_and(|file| {
                let (view, file) = (file.read(cx), file.read(cx).file(cx));
                file.is_some_and(|file| file.path() == path && (file.is_binary() || view.is_ready()))
            })
        });
    }

    pub(super) fn all_files(&mut self) {
        self.click("sidebar-tab-all-files");
        self.wait("All files to list them", |view, cx| {
            let all_files =
                selected_pane(view).and_then(|pane| pane.read(cx).diff.as_ref().map(|d| d.all_files.clone()));
            all_files.is_some_and(|all_files| all_files.read(cx).is_listed())
        });
    }

    pub(super) fn view_file(&mut self, path: &str) {
        self.click(format!("all-file-{path}"));
        self.file_shown(path);
    }

    pub(super) fn file_shown(&mut self, path: &str) {
        self.wait("the file tab to show it", |view, cx| {
            let viewer = selected_pane(view).and_then(|pane| pane.read(cx).diff.as_ref().map(|d| d.viewer.clone()));
            viewer.is_some_and(|viewer| {
                let viewer = viewer.read(cx);
                viewer.path() == Some(path)
                    && (viewer.shown_text(cx).is_some()
                        || viewer.shown_image(cx).is_some()
                        || viewer.shown_video().is_some())
            })
        });
    }

    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    pub(super) fn file_changed(&mut self, path: &str, text: &str) {
        self.live_hub.as_ref().expect("a screen on a hub").update_all_files(|f| f.worktree_texts.write(path, text));
        self.update_pane(WorkspacePane::shown);
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn start_comment(&mut self, line: u32) {
        let view = self.view.clone();
        let (comments, path) = self.cx.update(|cx| {
            let pane = selected_pane(view.read(cx)).unwrap();
            let diff = pane.read(cx).diff.as_ref().unwrap();
            (diff.comments.clone(), diff.file.read(cx).path.clone().unwrap())
        });
        self.cx
            .update_window(self.handle, |_, window, cx| {
                comments.update(cx, |f, cx| {
                    f.start_comment(LineAt { path, side: DiffSide::New, line, range: None }, window, cx);
                });
            })
            .unwrap();
        self.frame();
    }
}
