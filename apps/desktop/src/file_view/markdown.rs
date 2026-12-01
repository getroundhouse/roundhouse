use gpui_kit::assets::IconName as Lucide;

use crate::shared_choice::OnASwitch;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MarkdownView {
    #[default]
    Preview,
    Source,
}

impl OnASwitch for MarkdownView {
    const ALL: &'static [Self] = &[Self::Preview, Self::Source];

    fn id(self) -> &'static str {
        match self {
            Self::Preview => "markdown-preview",
            Self::Source => "markdown-source",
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
