//! A Markdown file and an SVG drawing each show as they're meant to be seen, or as their source, and a changed SVG's
//! diff shows as pictures or as lines by the same choice. Every workspace shares it until the app quits.

use gpui_kit::assets::IconName as Lucide;

use crate::shared_choice::OnASwitch;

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
