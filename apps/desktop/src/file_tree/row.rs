use gpui_kit::component::{Icon, IconName};
use look::{IconSizing as _, Typeset as _};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, Pixels, Styled as _, div, px};
use look::{FILE_ICON, file_icon};

/// Where `look::ListRow` starts what it holds.
const PADDING: look::Space = look::Space::Small;
const GAP: look::Space = look::Space::Small;
/// How big a folder's chevron is in Changes, among the folder's names in code.
const CHEVRON: look::IconSize = look::IconSize::Small;
/// How much further in from its left a chevron's drawing starts than a folder's icon's does.
const CHEVRON_ROOM: Pixels = px(2.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum List {
    AllFiles,
    Changes,
}

impl List {
    fn indent(self) -> Pixels {
        match self {
            List::AllFiles => FILE_ICON.size() + GAP.size(),
            // Under the folder's icon, as All files' are under its name, with each chevron's drawing level with the
            // icon's.
            List::Changes => CHEVRON.size() + GAP.size() - CHEVRON_ROOM,
        }
    }

    /// Where a folder's guide is, under the middle of what starts the folder's row.
    fn guide(self) -> Pixels {
        match self {
            List::AllFiles => FILE_ICON.size() / 2.,
            List::Changes => CHEVRON.size() / 2.,
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "folders are never nested deep enough to lose precision")]
    fn inset(self, depth: usize) -> Pixels {
        PADDING.size() + self.indent() * depth as f32
    }
}

pub(crate) fn row_frame(id: String, list: List, depth: usize, showing: bool) -> look::ListRow {
    let guides = (0..depth).map(move |level| {
        div().absolute().top_0().bottom_0().left(list.inset(level) + list.guide()).child(look::line().down())
    });
    look::list_row(ElementId::Name(id.into()), look::RowSize::Small)
        .indent(list.inset(depth) - PADDING.size())
        .chosen(showing)
        .children(guides)
}

/// All files is the only list that shows a file's kind.
pub(crate) fn file_frame(id: String, path: &str, depth: usize, showing: bool, cx: &App) -> look::ListRow {
    row_frame(id, List::AllFiles, depth, showing).child(file_icon(path, cx))
}

pub(crate) fn folder_row(
    id: String,
    list: List,
    names: &[String],
    depth: usize,
    open: bool,
    icon: impl IntoElement,
    cx: &App,
) -> look::ListRow {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
    row_frame(id, list, depth, false)
        .when(list == List::Changes, |d| d.child(Icon::new(chevron).sized(CHEVRON).text_color(colors.text_faint)))
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .typeset_code(cx)
                .text_color(muted)
                .child(names.join(" / ")),
        )
}
