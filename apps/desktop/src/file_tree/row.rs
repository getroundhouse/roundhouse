use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{FILE_ICON, IconSizing as _, Typeset as _, file_icon};

/// Where `look::ListRow` starts what it holds.
const PADDING: look::Space = look::Space::Small;
const GAP: look::Space = look::Space::Small;
/// How big a folder's chevron is in Changes, among the folder's names in code.
const CHEVRON: look::IconSize = look::IconSize::Small;
/// How much further in from its left a chevron's drawing starts than a folder's icon's does.
const CHEVRON_ROOM: Pixels = px(2.0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum List {
    AllFiles,
    Changes,
}

impl List {
    fn indent(self, window: &Window) -> Pixels {
        match self {
            List::AllFiles => FILE_ICON.size(window) + GAP.size(),
            // Under the folder's icon, as All files' are under its name, with each chevron's drawing level with the
            // icon's.
            List::Changes => CHEVRON.size(window) + GAP.size() - CHEVRON_ROOM,
        }
    }

    /// Where a folder's guide is, under the middle of what starts the folder's row.
    fn guide(self, window: &Window) -> Pixels {
        match self {
            List::AllFiles => FILE_ICON.size(window) / 2.0,
            List::Changes => CHEVRON.size(window) / 2.0,
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "folders are never nested deep enough to lose precision")]
    fn inset(self, depth: usize, window: &Window) -> Pixels {
        PADDING.size() + self.indent(window) * depth as f32
    }
}

fn row_frame(id: String, list: List, depth: usize, extra: Pixels, showing: bool, window: &Window) -> look::ListRow {
    let guides = (0..depth).map(move |level| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(list.inset(level, window) + list.guide(window))
            .child(look::line().down())
    });
    look::list_row(ElementId::Name(id.into()), look::RowSize::Small)
        .indent(list.inset(depth, window) - PADDING.size() + extra)
        .chosen(showing)
        .children(guides)
}

/// All files is the only list that shows a file's kind.
pub(crate) fn file_frame(
    id: String,
    path: &str,
    depth: usize,
    showing: bool,
    window: &Window,
    cx: &App,
) -> look::ListRow {
    row_frame(id, List::AllFiles, depth, px(0.0), showing, window).child(file_icon(path, window, cx))
}

/// Changes has no file icons, so each file reserves the chevron's slot to line up with a folder's icon at the same
/// depth and stay clear of a sibling folder's guide.
pub(crate) fn changes_file_frame(id: String, depth: usize, showing: bool, window: &Window) -> look::ListRow {
    row_frame(id, List::Changes, depth, CHEVRON.size(window) + GAP.size(), showing, window)
}

/// The folder a row is for. Its names are each folder's on the way down, where a row stands for several.
pub(crate) struct Folder<'a> {
    pub(crate) id: String,
    pub(crate) names: &'a [String],
    pub(crate) depth: usize,
    pub(crate) open: bool,
    pub(crate) chosen: bool,
}

pub(crate) fn folder_row(
    folder: Folder,
    list: List,
    icon: impl IntoElement,
    window: &Window,
    cx: &App,
) -> look::ListRow {
    let Folder { id, names, depth, open, chosen } = folder;
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
    row_frame(id, list, depth, px(0.0), chosen, window)
        .when(list == List::Changes, |d| {
            d.child(Icon::new(chevron).sized(CHEVRON, window).text_color(colors.text_faint))
        })
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .typeset_code(window, cx)
                .text_color(muted)
                .child(names.join(" / ")),
        )
}
