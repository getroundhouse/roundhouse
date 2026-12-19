//! One file tab, with the choice of file or workspace diff always at the same end.

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Styled, Window, div};
use look::{BarKind, BarSize, ButtonKind, ControlSize, Region, Space, SwitchKind};

pub(crate) fn mode(file: bool, switch: impl Fn(&mut App) + Clone + 'static) -> look::Switch {
    let to_file = switch.clone();
    look::switch(SwitchKind::Tracked)
        .words("show-current-file", "File", file, move |_, cx| {
            if !file {
                to_file(cx);
            }
        })
        .tooltip("Open current file")
        .words("show-workspace-diff", "Diff", !file, move |_, cx| {
            if file {
                switch(cx);
            }
        })
        .tooltip("Open workspace diff")
}

#[derive(Clone, Copy)]
pub(crate) enum Unchanged {
    Folded,
    All,
    Rendered,
}

impl Unchanged {
    fn tooltip(self) -> &'static str {
        match self {
            Self::Rendered => "Rendered Markdown shows the whole file",
            Self::All => "Collapse unchanged lines",
            Self::Folded => "Show all unchanged lines",
        }
    }

    pub(crate) fn beside(
        self,
        layout: look::Switch,
        toggle: impl Fn(&mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> Div {
        let divider = div().w(look::EDGE).h(look::IconSize::Regular.size(window)).bg(look::colors(cx).edge);
        let all = !matches!(self, Self::Folded);
        let icon = if all { IconName::FoldVertical } else { IconName::ChevronsUpDown };
        let context = look::icon_button("diff-whole-file", ButtonKind::Borderless, ControlSize::Regular, icon)
            .on(all)
            .off(matches!(self, Self::Rendered))
            .tooltip(self.tooltip())
            .on_click(move |_, _, cx| toggle(cx));
        tools().child(layout).child(divider).child(context)
    }
}

pub(crate) fn tools() -> Div {
    h_flex().flex_none().gap(Space::Small).whitespace_nowrap()
}

/// Folders give way first, then the name. Reserve the copy button's space even while the pointer is elsewhere.
pub(crate) fn header(
    path: &str,
    note: Option<String>,
    layout: Option<Div>,
    controls: Div,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = look::colors(cx);
    let (folders, name) = crate::file_tree::split(path);
    let location = h_flex()
        .min_w_0()
        .whitespace_nowrap()
        .when(!folders.is_empty(), |d| {
            d.child(
                div()
                    .min_w(Space::Large)
                    .flex_shrink(1000.0)
                    .overflow_hidden()
                    .text_ellipsis_start()
                    .text_right()
                    .text_color(colors.text_muted)
                    .child(folders.to_string()),
            )
        })
        .child(div().min_w_0().truncate().child(name.to_string()));
    let copy = look::copy_button("copy-file-path", path.to_string(), "Copy path", window, cx);
    let copy = copy.invisible().group_hover("file-bar", Styled::visible);
    let start = h_flex()
        .min_w_0()
        .gap(Space::Small)
        .child(location)
        .child(copy.flex_none())
        .children(note.map(|note| div().min_w_0().truncate().text_color(colors.text_muted).child(note)));
    let bar = look::bar(BarKind::Words, BarSize::Regular).group("file-bar").region(Region::FileBar);
    if let Some(layout) = layout {
        bar.child(start.flex_1()).child(layout).child(h_flex().flex_1().justify_end().child(controls))
    } else {
        bar.child(start).end(controls)
    }
}
