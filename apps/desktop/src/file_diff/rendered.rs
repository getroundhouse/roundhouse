use std::sync::Arc;

use client_transcript::{Document, FileLinks};
use client_ui::diff::Shown;
#[cfg(any(test, feature = "testing"))]
use gpui_kit::App;
use gpui_kit::{AnyElement, AppContext as _, Context, IntoElement as _};

use super::FileDiff;
#[cfg(any(test, feature = "testing"))]
use super::view::DiffView;

impl FileDiff {
    #[cfg(any(test, feature = "testing"))]
    pub fn rendered(&self, cx: &App) -> Option<String> {
        let (_, document) = self.rendered.as_ref()?;
        (self.view(cx) == DiffView::Rendered).then(|| document.read(cx).copied_whole())
    }

    pub(super) fn rendered_file(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let versions = self.comparison.shown.as_ref().and_then(|shown| shown.versions.clone());
        let Some(versions) = versions else {
            return if self.comparison.shown.as_ref().is_some_and(Shown::old_opened) {
                look::nothing_to_show("This file can't be read whole, so it can't show rendered").into_any_element()
            } else {
                look::nothing_to_show("Loading…").into_any_element()
            };
        };
        let document = match &self.rendered {
            Some((shown, document)) if Arc::ptr_eq(shown, &versions) => return document.clone().into_any_element(),
            Some((_, document)) => document.clone(),
            None => {
                // Local links would open editable files in the checkout.
                let links = if self.worktree(cx) { self.links.clone() } else { FileLinks::new(|_, _, _| {}) };
                cx.new(|cx| Document::new(cx).with_file_links(links))
            }
        };
        let path = self.path.as_deref().unwrap_or_default();
        let (was, is) = (versions.was.clone(), versions.is.clone());
        document.update(cx, |document, cx| document.show_changes(path, was, is, cx));
        self.rendered = Some((versions, document.clone()));
        document.into_any_element()
    }
}
