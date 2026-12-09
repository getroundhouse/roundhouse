//! A Markdown file and an SVG drawing each show as they're meant to be seen, or as their source, and a changed SVG's
//! diff shows as pictures or as lines by the same choice. Every workspace shares it until the app quits.

use std::num::NonZeroU32;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AnyElement, App, Context, IntoElement as _};

use super::FileView;
use crate::shared_choice::{OnASwitch, choose, chosen, switch, switch_with};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FilePreview {
    #[default]
    Preview,
    Source,
}

impl OnASwitch for FilePreview {
    const ALL: &'static [Self] = &[Self::Preview, Self::Source];

    fn id(self) -> &'static str {
        match self {
            Self::Preview => "file-preview",
            Self::Source => "file-source",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Preview => "Preview",
            Self::Source => "Source",
        }
    }

    fn icon(self) -> Lucide {
        match self {
            Self::Preview => Lucide::Eye,
            Self::Source => Lucide::CodeXml,
        }
    }
}

pub(crate) fn is_markdown(path: &str) -> bool {
    let language = look::language(path);
    language.eq_ignore_ascii_case("md") || language.eq_ignore_ascii_case("markdown")
}

/// An SVG goes by its name, as a Markdown file does, rather than by its text, which only says whether it can be drawn.
pub(crate) fn is_drawing(path: &str) -> bool {
    look::language(path).eq_ignore_ascii_case("svg")
}

impl FileView {
    /// A link to a line shows source for this visit. Choosing Preview or Source by hand still applies to every file.
    pub(crate) fn show_linked_line(&mut self, line: NonZeroU32, cx: &mut Context<Self>) {
        self.linked_line = Some(line);
        if let Some(lines) = self.contents.lines() {
            lines.update(cx, |lines, cx| lines.show_line(line, cx));
        }
        cx.notify();
    }

    pub(super) fn previewed(&self, cx: &App) -> bool {
        self.linked_line.is_none() && chosen::<FilePreview>(cx) == FilePreview::Preview
    }

    pub(super) fn preview_changed(&mut self, cx: &mut Context<Self>) {
        // When the rendering takes the lines' place, they may never see the keyboard leave.
        self.keyboard_left(cx);
        self.linked_line = None;
        self.in_window(cx, Self::place_the_keyboard);
        self.catch_up_pictures(cx);
        cx.notify();
    }

    pub(super) fn preview_switch(&self, cx: &Context<Self>) -> AnyElement {
        if self.linked_line.is_none() {
            return switch::<FilePreview>(cx);
        }
        let view = cx.weak_entity();
        switch_with(FilePreview::ALL, FilePreview::Source, move |choice, cx| {
            if choice == chosen::<FilePreview>(cx) {
                let _ = view.update(cx, Self::preview_changed);
            } else {
                choose(choice, cx);
            }
        })
        .into_any_element()
    }
}
