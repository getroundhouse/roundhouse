//! Every workspace shares the choice until the app quits, as it shares the sidebar's.

use gpui_kit::assets::IconName as Lucide;

use crate::file_view::is_markdown;
use crate::shared_choice::OnASwitch;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffView {
    #[default]
    Unified,
    Split,
    WholeFile,
    /// Each block removed is struck through on red, and each added is on green. Another file shows in one column while
    /// it's chosen.
    Rendered,
}

impl OnASwitch for DiffView {
    const ALL: &'static [Self] = &[Self::Unified, Self::Split, Self::WholeFile, Self::Rendered];

    fn id(self) -> &'static str {
        match self {
            Self::Unified => "diff-unified",
            Self::Split => "diff-split",
            Self::WholeFile => "diff-whole-file",
            Self::Rendered => "diff-rendered",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Unified => "Unified",
            Self::Split => "Split",
            Self::WholeFile => "Whole file",
            Self::Rendered => "Rendered",
        }
    }

    fn icon(self) -> Lucide {
        match self {
            Self::Unified => Lucide::TextAlignStart,
            Self::Split => Lucide::Columns2,
            Self::WholeFile => Lucide::FileText,
            Self::Rendered => Lucide::Eye,
        }
    }
}

impl DiffView {
    const OF_LINES: &'static [Self] = &[Self::Unified, Self::Split, Self::WholeFile];

    /// Rendered only if it's Markdown, and otherwise in one column.
    pub(super) fn of(self, path: &str) -> Self {
        if self == Self::Rendered && !is_markdown(path) { Self::Unified } else { self }
    }

    pub(super) fn for_file(path: &str) -> &'static [Self] {
        if is_markdown(path) { Self::ALL } else { Self::OF_LINES }
    }

    pub(super) fn split(self) -> bool {
        self == Self::Split
    }

    pub(super) fn everything(self) -> bool {
        self == Self::WholeFile
    }
}
