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

#[cfg(test)]
mod tests {
    use super::{FilePreview, is_drawing, is_markdown};
    use crate::shared_choice::OnASwitch as _;

    /// The switch shows them in this order, each an icon with its name as its tooltip.
    #[spec_link::spec(
        "files.md",
        "a-markdown-file-or-an-svg-drawing-can-show-as-its-source-instead-with-a-switch-at-the-right-end-of-the-file-bar"
    )]
    #[test]
    fn the_switch_s_choices_are_preview_and_source() {
        let names: Vec<&str> = FilePreview::ALL.iter().map(|choice| choice.name()).collect();

        assert_eq!(names, ["Preview", "Source"]);
        assert_eq!(FilePreview::default(), FilePreview::Preview, "a file shows rendered until Source is chosen");
    }

    #[spec_link::spec(
        "files/markdown.md",
        "a-markdown-file-shows-rendered-in-a-column-as-wide-as-the-chat-s-as-the-chat-draws-markdown"
    )]
    #[test]
    fn a_file_is_markdown_by_its_name() {
        assert!(is_markdown("README.md") && is_markdown("docs/notes.markdown") && is_markdown("NOTES.MD"));
        assert!(!is_markdown("notes.txt") && !is_markdown("docs.md/notes.txt"));
    }

    #[spec_link::spec(
        "files/images-and-videos.md",
        "an-svg-drawing-shows-as-its-picture-as-an-image-does-at-the-size-it-says-it-is"
    )]
    #[test]
    fn a_file_is_a_drawing_by_its_name() {
        assert!(is_drawing("logo.svg") && is_drawing("icons/Logo.SVG"));
        assert!(!is_drawing("logo.png") && !is_drawing("logo.svg.txt"));
    }
}
