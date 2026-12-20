//! One file tab, with the choice of file or workspace diff always at the same end.

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Anchor, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, StyledText, TestSupportExt as _, TextLayout, Window, div,
    relative,
};
use look::{BarKind, BarSize, ButtonKind, ControlSize, IconSizing as _, Region, Space, SwitchKind, Tooltipped as _};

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

/// The file the bar names at its start.
pub(crate) struct Named<'a> {
    pub(crate) path: &'a str,
    /// Git ignores it, which a mark after its name says.
    pub(crate) ignored: bool,
    pub(crate) renamed: Option<String>,
    pub(crate) machine: Option<SharedString>,
}

/// A worktree file's path keeps to half the bar, and a diff's to what its `layout` leaves it at one side of the middle,
/// short of [`CLEAR`]. What's `said` of the file takes the room the path and the controls leave, and where that's too
/// little, it leaves. Short of room for the controls, the folders give way, then the name. Reserve the copy button's
/// space even while the pointer is elsewhere.
pub(crate) fn header(
    named: Named<'_>,
    layout: Option<Div>,
    said: Option<String>,
    controls: Option<Div>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = look::colors(cx);
    let Named { path, ignored, renamed, machine } = named;
    let location = Location { path: path.to_string().into() };
    let copy = look::copy_button("copy-file-path", path.to_string(), "Copy path", window, cx);
    let copy = copy.invisible().group_hover("file-bar", Styled::visible);
    let start = h_flex()
        .min_w_0()
        .gap(Space::Small)
        .child(location)
        .children(ignored.then(|| ignored_mark(window, cx)))
        .child(copy.flex_none())
        .children(renamed.map(|note| div().min_w_0().truncate().text_color(colors.text_muted).child(note)));
    let bar = look::bar(BarKind::Words, BarSize::Regular).group("file-bar").region(Region::FileBar);
    if let Some(layout) = layout {
        // Inside the path's side, which stays as wide as the other, so the layout stays in the middle.
        let start = h_flex().flex_1().min_w_0().child(start.mr(CLEAR));
        bar.child(start).child(layout).child(h_flex().flex_1().justify_end().children(controls))
    } else {
        // As far from the controls as from the path, so what's said isn't taken for part of the control beside it.
        let end = h_flex().flex_1().gap(Space::XLarge).child(said_of_it(said, window, cx)).children(controls);
        // Outside the worktree the absolute path and machine share the room up to the controls.
        let start = match machine {
            Some(name) => {
                start.child(div().flex_none().max_w(relative(0.5)).truncate().text_color(colors.text_muted).child(name))
            }
            None => start.max_w(relative(0.5)),
        };
        bar.child(start).child(end)
    }
}

/// A path's folders and its name. While the bar has cut any of it short, the pointer resting on it shows it whole on a
/// card.
#[derive(IntoElement)]
struct Location {
    path: SharedString,
}

impl RenderOnce for Location {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (folders, name) = crate::file_tree::split(&self.path);
        // As the frame before laid it out, which is what the pointer is over.
        let cut = window.use_keyed_state("file-path-cut", cx, |_, _| false);
        let folders = (!folders.is_empty()).then(|| Written::new(folders));
        let name = Written::new(name);
        let laid_out: Vec<_> = folders.iter().chain([&name]).map(Written::laid_out).collect();
        let measured = cut.clone();
        let written = h_flex()
            .id("file-path")
            .min_w_0()
            .whitespace_nowrap()
            .children(folders.map(|folders| {
                div()
                    .min_w(Space::Large)
                    .flex_shrink(GIVES_WAY_FIRST)
                    .overflow_hidden()
                    .text_ellipsis_start()
                    .text_right()
                    .text_color(look::colors(cx).text_muted)
                    .child(folders.text)
            }))
            .child(div().id("file-name").min_w_0().truncate().child(name.text).test_support())
            .on_prepaint(move |_, _, cx| {
                let shortened = laid_out.iter().any(|(whole, shown)| shown.text() != **whole);
                measured.update(cx, |cut, _| *cut = shortened);
            })
            .test_support();
        let whole = self.path;
        let card = look::hover_card("file-path-hover")
            .anchor(Anchor::TopLeft)
            .trigger_style(StyleRefinement::default().min_w_0())
            .trigger(written);
        if !*cut.read(cx) {
            return card;
        }
        card.content(move |_, window, cx| {
            crate::says_more::card(Region::FilePath, None, vec![whole.to_string()], window, cx)
        })
    }
}

/// A part of the path, with what's laid out of it, which says whether the bar shortened it.
struct Written {
    whole: SharedString,
    text: StyledText,
}

impl Written {
    fn new(whole: &str) -> Self {
        let whole = SharedString::from(whole.to_string());
        Self { text: StyledText::new(whole.clone()), whole }
    }

    fn laid_out(&self) -> (SharedString, TextLayout) {
        (self.whole.clone(), self.text.layout().clone())
    }
}

/// So much more than the name's that no part of what the path gives up comes from the name while a folder shows.
const GIVES_WAY_FIRST: f32 = 1_000_000.0;

/// With the bar's own gap, the room the path keeps clear of what comes after it on the bar.
const CLEAR: Space = Space::Large;

/// A line that fills the room it's given, wraps, and shows only its first line. So short of room for what's said, it
/// wraps out of sight whole, and is never cut partway. It's laid over the room rather than in it, so it asks for
/// none: the bar is never wider for what it says.
fn said_of_it(said: Option<String>, window: &Window, cx: &App) -> impl IntoElement {
    let muted = look::colors(cx).text_muted;
    let said =
        said.map(|said| div().id("file-said").flex_none().ml(CLEAR).text_color(muted).child(said).test_support());
    let line = h_flex()
        .absolute()
        .inset_0()
        .flex_row_reverse()
        .flex_wrap()
        .content_start()
        .overflow_hidden()
        .whitespace_nowrap()
        // Nothing wide, since the first thing on a line never wraps, and what's said has to. As tall as the line, so
        // what wraps goes below it and out of sight.
        .child(div().flex_none().h_full())
        .children(said);
    div().id("file-said-room").relative().flex_1().min_w_0().h(window.line_height()).child(line).test_support()
}

fn ignored_mark(window: &Window, cx: &App) -> impl IntoElement {
    const SAID: &str = "Ignored by Git";
    let icon = Icon::new(IconName::EyeOff).sized(look::IconSize::Small, window);
    let mark = div().id("file-ignored").flex_none().aria_label(SAID).says(SAID, window).test_support();
    mark.child(icon.text_color(look::colors(cx).text_muted))
}
