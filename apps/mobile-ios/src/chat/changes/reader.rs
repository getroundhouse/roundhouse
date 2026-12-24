use std::ops::Range;
use std::rc::Rc;

use client_ui::diff::feed::{Fed, Format};
use client_ui::diff::{Comparison, Host, Opened};
use client_ui::review::{ChangedEntry, Diffed, Review, ReviewEvent};
use code_view::{CodeView, LongLines};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Task, TestSupportExt as _, Window, div, px,
};

use super::lines;
use crate::chrome;

pub(super) struct Reader {
    pub(super) entry: ChangedEntry,
    source: Entity<Review>,
    comparison: Comparison,
    opened: Opened,
    viewer: Option<Entity<CodeView>>,
    feeding: Option<Task<()>>,
    pub(super) edit: usize,
    pub(super) targets: Vec<usize>,
    _loaded: Subscription,
}

impl Host for Reader {
    fn comparison(&mut self) -> &mut Comparison {
        &mut self.comparison
    }
}

impl Reader {
    pub(super) fn new(source: Entity<Review>, entry: ChangedEntry, cx: &mut Context<Self>) -> Self {
        let loaded = cx.subscribe(&source, |reader: &mut Self, _, event, cx| {
            if matches!(event, ReviewEvent::Loaded) {
                reader.show_file(cx);
            }
        });
        let mut reader = Self {
            entry,
            source,
            comparison: Comparison::default(),
            opened: Opened::default(),
            viewer: None,
            feeding: None,
            edit: 0,
            targets: Vec::new(),
            _loaded: loaded,
        };
        reader.show_file(cx);
        reader
    }

    pub(super) fn show_file(&mut self, cx: &mut Context<Self>) {
        let source = self.source.read(cx);
        // A patch that finished behind the chat can wait until resume to open its base.
        if !source.worktree_readable() {
            return;
        }
        self.comparison.show_file(&self.source, !source.read_failed(), cx);
        if self.comparison.shown.is_none() {
            self.feeding = None;
            self.viewer = None;
            self.targets.clear();
            self.edit = 0;
        }
        cx.notify();
    }

    pub(super) fn open(&mut self, lines: Range<u32>, cx: &mut Context<Self>) {
        let commit = self.source.read(cx).base_commit();
        self.opened.open(commit, lines);
        self.comparison.invalidate();
        cx.notify();
    }

    pub(super) fn jump(&mut self, edit: usize, cx: &mut Context<Self>) {
        if let (Some(viewer), Some(row)) = (&self.viewer, self.targets.get(edit)) {
            self.edit = edit;
            viewer.update(cx, |code, cx| code.scroll_to_row(*row, cx));
            cx.notify();
        }
    }

    /// Keep an edit chosen with the arrows while it is in view, even if too close to the end to scroll to the top.
    fn scrolled(&mut self, visible: Range<usize>, cx: &mut Context<Self>) {
        if self.targets.len() < 2 || self.targets.get(self.edit).is_some_and(|row| visible.contains(row)) {
            return;
        }
        let edit = self.targets.partition_point(|row| *row <= visible.start).saturating_sub(1);
        if self.edit != edit {
            self.edit = edit;
            cx.notify();
        }
    }

    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.comparison.needs_layout() {
            return;
        }
        let Some(shown) = &self.comparison.shown else { return };
        let file = shown.file.clone();
        let (_, building) = shown.layout(&self.opened, Format::Compact, false, &[], None, px(0.0));
        let job = cx.background_spawn(async move {
            let fed = building.await;
            let targets = fed.edit_rows(&file);
            (fed, targets)
        });
        self.feeding = Some(cx.spawn_in(window, async move |this, cx| {
            let (fed, targets) = job.await;
            let _ = this.update_in(cx, |reader, window, cx| {
                reader.feeding = None;
                reader.put(fed, targets, window, cx);
            });
        }));
    }

    fn put(&mut self, fed: Fed, targets: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((lines, _)) = fed.columns.into_iter().next() else { return };
        let viewer = self.viewer.get_or_insert_with(|| {
            let reader = cx.weak_entity();
            cx.new(|cx| {
                let mut code = CodeView::new(window, cx);
                code.set_long_lines(LongLines::Wrap, window, cx);
                code.on_visible_rows(move |rows, cx| {
                    let _ = reader.update(cx, |reader, cx| reader.scrolled(rows, cx));
                });
                code
            })
        });
        let reader = cx.weak_entity();
        let draw = Rc::new(move |key, room: code_view::RowSpace, window: &mut Window, cx: &mut gpui_kit::App| {
            lines::between(fed.bands.get(&key), room.gutter, &reader, window, cx)
        });
        viewer.update(cx, |code, cx| {
            code.draw_rows_with(draw, cx);
            code.show(lines, window, cx);
        });
        self.edit = self.edit.min(targets.len().saturating_sub(1));
        self.targets = targets;
        cx.notify();
    }

    fn message(&self, cx: &gpui_kit::App) -> Option<(&'static str, SharedString)> {
        let source = self.source.read(cx);
        let diffed = if source.read_failed() { Diffed::Failed } else { source.diffed() };
        Some(match diffed.patch() {
            Err(message) if diffed == Diffed::Failed => ("diff-failed", message.into()),
            Err(message) => ("diff-unavailable", message.into()),
            Ok(file) if file.is_binary() => ("diff-binary", "This file has no text diff".into()),
            Ok(file) if file.hunks().is_empty() => {
                let from = file.old_path().filter(|old| *old != file.path());
                let text = from.map_or_else(
                    || "Nothing in this file's lines changed".into(),
                    |old| format!("Renamed from {old}").into(),
                );
                ("diff-no-lines", text)
            }
            Ok(_) if self.viewer.is_none() => ("diff-loading", Diffed::LOADING.into()),
            Ok(_) => return None,
        })
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare(window, cx);
        if let Some((id, message)) = self.message(cx) {
            return div().id(id).test_support().size_full().child(chrome::empty(message, ""));
        }
        div().id("diff-lines").test_support().size_full().children(self.viewer.clone())
    }
}
