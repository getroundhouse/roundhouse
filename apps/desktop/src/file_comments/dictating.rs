//! Hidden or repurposed comments can't keep the microphone, even though the workspace keeps their input.

use client_core::hints::Field;
use gpui_kit::{App, Context, Window};

use super::{Comments, CommentsEvent, LineAt};

impl Comments {
    pub(super) fn about(&self, typed: &str, cx: &App) -> dictation_ui::About {
        let Some(draft) = &self.draft else { return dictation_ui::About::default() };
        let review = self.review.read(cx);
        let listing = review.listing();
        let changed =
            listing.into_iter().flat_map(|listing| listing.rows.iter()).map(|file| file.path.as_ref()).collect();
        let picked = Field::DiffComment { typed, path: &draft.position.path, changed }.picked();
        dictation_ui::About::new(self.dictated_within(cx), picked)
    }

    pub(super) fn dictated(&mut self, event: &dictation_ui::Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            dictation_ui::Event::Ended { submit: true } => self.save_draft(window, cx),
            dictation_ui::Event::Ended { submit: false } | dictation_ui::Event::Started => {}
            dictation_ui::Event::Error(message) => cx.emit(CommentsEvent::Error(message.clone())),
        }
    }

    pub(super) fn dictated_within(&self, cx: &App) -> dictation_ui::Within {
        let workspace = Some(self.review.read(cx).workspace_id().to_string());
        dictation_ui::Within { workspace, ..dictation_ui::Within::default() }
    }

    pub fn set_in_sight(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.in_sight = shown;
        if !shown {
            self.blocked = None;
            self.drag = None;
            self.shown = None;
        }
        if self.links.set_shown(shown) {
            cx.notify();
        }
        self.update_dictation(cx);
    }

    pub(super) fn update_dictation(&self, cx: &mut Context<Self>) {
        if let Some(draft) = &self.draft {
            let shown = !draft.pending() && self.dictation_is_shown(&draft.position);
            draft.editor.dictation.update(cx, |field, cx| field.set_enabled(shown, cx));
        }
    }

    pub(super) fn dictation_is_shown(&self, position: &LineAt) -> bool {
        self.in_sight && self.shows(position)
    }

    pub(super) fn shows(&self, position: &LineAt) -> bool {
        self.shown.as_ref().is_some_and(|s| {
            s.path == position.path
                && (s.columns.is_some() || super::current_line(position.side, position.line, position.range).is_some())
        })
    }
}
