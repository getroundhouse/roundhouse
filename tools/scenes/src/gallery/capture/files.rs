use desktop::file_diff::LineAt;
use desktop::workspace_pane::WorkspacePane;
use protocol::model::DiffSide;

use super::{Driver, selected_pane};

impl Driver {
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
                viewer.path.as_deref() == Some(path)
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
        let file = self.cx.update(|cx| {
            selected_pane(view.read(cx)).and_then(|pane| pane.read(cx).diff.as_ref().map(|d| d.file.clone()))
        });
        self.cx
            .update_window(self.handle, |_, window, cx| {
                file.unwrap().update(cx, |f, cx| {
                    let path = f.path.clone().unwrap();
                    f.start_comment(LineAt { path, side: DiffSide::New, line }, window, cx);
                });
            })
            .unwrap();
        self.frame();
    }
}
