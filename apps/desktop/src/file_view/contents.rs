use client_core::unsaved_edit::ReadIn;
use code_view::CodeView;
use gpui_kit::Entity;

use super::editing::Editing;
use super::reading::Unshown;
use super::video::FileVideo;
use crate::file_image::FileImage;

/// What the file tab shows of a file.
pub(super) enum Contents {
    Loading,
    /// A file's lines, which the person types in, kept while the same file is read again.
    Lines(Editing),
    Image(FileImage),
    /// An SVG, which shows as its picture or as its lines.
    Drawing(FileImage, Editing),
    Video(FileVideo),
    Instead(Unshown),
}

impl Contents {
    pub(super) fn image(&self) -> Option<&FileImage> {
        match self {
            Contents::Image(image) | Contents::Drawing(image, _) => Some(image),
            Contents::Loading | Contents::Lines(_) | Contents::Video(_) | Contents::Instead(_) => None,
        }
    }

    /// An image zooms, and a drawing doesn't.
    pub(super) fn zoomed(&self) -> Option<&FileImage> {
        match self {
            Contents::Image(image) => Some(image),
            Contents::Loading
            | Contents::Lines(_)
            | Contents::Drawing(..)
            | Contents::Video(_)
            | Contents::Instead(_) => None,
        }
    }

    pub(super) fn lines(&self) -> Option<&Entity<CodeView>> {
        Some(&self.editing()?.lines)
    }

    pub(super) fn editing(&self) -> Option<&Editing> {
        match self {
            Contents::Lines(editing) | Contents::Drawing(_, editing) => Some(editing),
            Contents::Loading | Contents::Image(_) | Contents::Video(_) | Contents::Instead(_) => None,
        }
    }

    pub(super) fn merging_read(&self) -> Option<&ReadIn> {
        self.editing()?.edit.merging().map(|(_, read)| read)
    }

    pub(super) fn editing_mut(&mut self) -> Option<&mut Editing> {
        match self {
            Contents::Lines(editing) | Contents::Drawing(_, editing) => Some(editing),
            Contents::Loading | Contents::Image(_) | Contents::Video(_) | Contents::Instead(_) => None,
        }
    }
}
