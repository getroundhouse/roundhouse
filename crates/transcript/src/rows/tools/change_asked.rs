use std::rc::Rc;

use client_core::Given;
use client_core::calls::count;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};
use look::{Typeset as _, language};

use super::{files, marks, numbered, patch};
use crate::calls::lines::Section;
use crate::find::Marks;

pub(crate) struct ChangeAsked {
    /// Its file, or for a patch of several, how many.
    pub(crate) path: String,
    files: Vec<FileAsked>,
}

struct FileAsked {
    /// Said over its lines when the change is to several files.
    label: String,
    path: String,
    /// Empty for a file it deletes.
    sections: Rc<Vec<Section>>,
}

impl ChangeAsked {
    pub(crate) fn of(given: &Given) -> Option<Self> {
        let one = |path: &str, sections| vec![FileAsked { label: path.into(), path: path.into(), sections }];
        let files = match given {
            Given::Edit(edit) => one(edit.path, Rc::new(files::edited(edit, None))),
            Given::Write(write) => one(write.path, Rc::new(files::written(write, None))),
            Given::Patch(patch) => patch::asked(patch)
                .into_iter()
                .map(|(label, path, sections)| FileAsked { label, path: path.into(), sections })
                .collect(),
            Given::Command(_) | Given::Input(_) | Given::MainInput(_) => return None,
        };
        let path = match files.as_slice() {
            [file] => file.label.clone(),
            files => count(files.len(), "file", "files"),
        };
        let files =
            files.into_iter().map(|file| FileAsked { sections: marks::marked(&file.sections), ..file }).collect();
        Some(Self { path, files })
    }

    /// Whether it changes more than one file, which is asked about as several edits.
    pub(crate) fn several(&self) -> bool {
        self.files.len() > 1
    }

    /// Nothing in them is found, since what's asked isn't in the transcript.
    pub(crate) fn rows(&self, window: &Window, cx: &App) -> Vec<AnyElement> {
        let none = Marks::default();
        let muted = look::colors(cx).text_muted;
        // A path in the code font, since it's what you'd copy or type, and a word as a detail.
        let label = || div().px(look::Space::Medium).text_color(muted);
        let mut rows = Vec::new();
        for file in &self.files {
            if self.several() {
                rows.push(label().typeset_code(window, cx).child(file.label.clone()).into_any_element());
            }
            if file.sections.is_empty() {
                rows.push(label().typeset(look::Type::Detail, window).child("Deleted").into_any_element());
            }
            let language = language(&file.path);
            rows.extend(
                file.sections
                    .iter()
                    .flat_map(|section| numbered::rows(language, section, &none, None, numbered::BAR, window, cx)),
            );
        }
        rows
    }
}
