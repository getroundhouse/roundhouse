//! The rows of a list to pick several from: a checkbox, a picture, a name, and at its end whether it's linked to
//! GitHub or what's wrong with it. And a row that does something, such as opening a step.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled, TestSupportExt as _, Window,
    div, px,
};

use super::Undecided;
use crate::{Corner, EDGE, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Type, Typeset as _, colors};

/// A checkbox, which says a row is one of several that can be picked. Checked, it's filled as a main action is.
pub fn checkbox(checked: bool) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let (fill, edge) = if checked { (colors.main, colors.main) } else { (colors.inset, colors.control_edge) };
        div()
            .flex_none()
            .size(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .corners(Corner::InlineControl)
            .border(EDGE)
            .border_color(edge)
            .bg(fill)
            .children(
                checked.then(|| Icon::new(Lucide::Check).sized(IconSize::Small, window).text_color(colors.on_main)),
            )
            .into_any_element()
    })
}

/// What stands for a row's owner beside its name.
#[derive(Clone)]
pub enum Pictured {
    /// A made-up picture for the owner, as its picture on its git host would be: the same for each of its rows.
    Owner(SharedString),
    /// A folder, for one used where it is, which has no owner.
    Folder,
    /// A folder in the colour of what's added, for a repository that doesn't exist yet and is made with the rest.
    Made,
}

const TILE: gpui_kit::Pixels = px(20.0);

fn picture(pictured: &Pictured, window: &Window, cx: &App) -> gpui_kit::AnyElement {
    let colors = colors(cx);
    let tile = div().flex_none().size(TILE).flex().items_center().justify_center().rounded(px(5.0)).overflow_hidden();
    match pictured {
        Pictured::Made => tile
            .child(Icon::new(Lucide::FolderPlus).sized(IconSize::Large, window).text_color(colors.added))
            .into_any_element(),
        Pictured::Folder => tile
            .child(Icon::new(Lucide::Folder).sized(IconSize::Large, window).text_color(colors.text_muted))
            .into_any_element(),
        Pictured::Owner(owner) => {
            // Five cells a side, mirrored, from the owner's name, so each owner has one picture and keeps it.
            let seed = owner.bytes().fold(7u32, |seed, byte| seed.wrapping_mul(31).wrapping_add(u32::from(byte)));
            let inks = [
                gpui_kit::rgb(0x5b_8def),
                gpui_kit::rgb(0x4f_b286),
                gpui_kit::rgb(0xd9_903d),
                gpui_kit::rgb(0xb0_7ad6),
            ];
            let ink = inks[(seed % 4) as usize];
            let rows = (0..5u32).map(|row| {
                h_flex().children((0..5u32).map(move |column| {
                    let half = if column > 2 { 4 - column } else { column };
                    let on = (seed >> (row * 3 + half)) & 1 == 1;
                    let cell = div().size(px(3.0));
                    if on { cell.bg(ink) } else { cell }
                }))
            });
            tile.bg(gpui_kit::rgb(0xe9_e4df)).child(v_flex().children(rows)).into_any_element()
        }
    }
}

/// What's in a row's first place.
#[derive(Clone, Copy, PartialEq)]
pub enum Slot {
    /// A checkbox, while the row can still be ticked or not.
    Box(bool),
    /// It's being brought in.
    Working,
    /// It's in.
    Done,
    /// It's in the project already, said by a tick with no box, where nothing here takes it out.
    In,
    /// A ticked box that's a cross while the pointer is over the row, for a row that can only be taken out.
    BoxThenCross,
}

/// What a row of the list a project is made from shows.
struct Says {
    slot: Slot,
    pictured: Pictured,
    name: SharedString,
    /// Whether its repository is linked to one on GitHub, which GitHub's mark at its end says.
    linked: bool,
    /// Why it couldn't be brought in, said by a mark at its end and by the row's tooltip, so the row keeps its height.
    alert: Option<SharedString>,
    /// What it can't do as it is, said by a quieter mark where GitHub's would be and by the row's tooltip.
    warns: Option<SharedString>,
}

/// What's in a row's first place.
fn first(slot: Slot, name: &SharedString, group: &SharedString, window: &Window, cx: &App) -> gpui_kit::AnyElement {
    let colors = colors(cx);
    let mark = |icon: Icon, color| {
        div().flex_none().size(px(16.0)).flex().items_center().justify_center().child(icon.text_color(color))
    };
    match slot {
        Slot::Box(checked) => checkbox(checked).into_any_element(),
        Slot::Working => mark(Icon::new(IconName::LoaderCircle).sized(IconSize::Regular, window), colors.text_muted)
            .into_any_element(),
        Slot::Done => mark(Icon::new(Lucide::Check).sized(IconSize::Regular, window), colors.done).into_any_element(),
        Slot::In => {
            mark(Icon::new(Lucide::Check).sized(IconSize::Regular, window), colors.text_muted).into_any_element()
        }
        Slot::BoxThenCross => {
            let cross = mark(Icon::new(IconName::Close).sized(IconSize::Regular, window), colors.text_muted);
            div()
                .id(SharedString::from(format!("out-{name}")))
                .relative()
                .flex_none()
                .size(px(16.0))
                .child(div().group_hover(group.clone(), Styled::invisible).child(checkbox(true)))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .invisible()
                        .group_hover(group.clone(), Styled::visible)
                        .child(cross),
                )
                .test_support()
                .into_any_element()
        }
    }
}

fn project_row(says: Says) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let Says { slot, pictured, name, linked, alert, warns } = says;
        let group = SharedString::from(format!("row-{name}"));
        let mark = |icon: Icon, color| {
            div().flex_none().size(px(16.0)).flex().items_center().justify_center().child(icon.text_color(color))
        };
        let first = first(slot, &name, &group, window, cx);
        let at_end = if linked {
            Some(Icon::new(Lucide::Github).sized(IconSize::Regular, window).text_color(colors.text_muted))
        } else {
            warns
                .is_some()
                .then(|| Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(colors.warning))
        };
        let linked = div().flex_none().size(px(16.0)).flex().items_center().justify_center().children(at_end);
        let row = crate::list_row(SharedString::from(format!("pick-{name}")), RowSize::Regular);
        let row = match alert.as_ref().or(warns.as_ref()) {
            Some(why) => row.tooltip(why.clone()),
            None => row,
        };
        let alert = alert.map(|_| mark(Icon::new(IconName::CircleX).sized(IconSize::Regular, window), colors.error));
        row.child(
            h_flex()
                .group(group)
                .w_full()
                .gap(Space::Small)
                .items_center()
                .child(first)
                .child(picture(&pictured, window, cx))
                .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(name))
                .children(alert)
                .child(linked)
                .into_any_element(),
        )
        .into_any_element()
    })
}

/// The picture of a repository on GitHub, drawn from its owner's name.
pub fn owned_by(owner: &'static str) -> Pictured {
    Pictured::Owner(owner.into())
}

/// A row of the list a project is made from, as it stands at rest.
pub fn row_of(slot: Slot, pictured: Pictured, name: &'static str, linked: bool) -> Undecided {
    project_row(Says { slot, pictured, name: name.into(), linked, alert: None, warns: None })
}

/// A row of that list that couldn't be brought in, which a mark at its end says, and its tooltip why.
pub fn row_failed(pictured: Pictured, name: &'static str, why: &'static str, linked: bool) -> Undecided {
    project_row(Says {
        slot: Slot::Box(true),
        pictured,
        name: name.into(),
        linked,
        alert: Some(why.into()),
        warns: None,
    })
}

/// A row of that list whose repository isn't linked to GitHub where that limits it, which a quieter mark at its end
/// says, and its tooltip why.
pub fn row_warned(pictured: Pictured, name: &'static str, why: &'static str) -> Undecided {
    project_row(Says {
        slot: Slot::Box(true),
        pictured,
        name: name.into(),
        linked: false,
        alert: None,
        warns: Some(why.into()),
    })
}

/// A row that isn't picked from: it has an icon where a checkbox would be, and does something, such as opening a step.
pub fn doing_row(icon: Lucide, words: impl Into<SharedString>, detail: impl Into<SharedString>) -> Undecided {
    let (words, detail) = (words.into(), detail.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        crate::list_row(SharedString::from(format!("do-{words}")), RowSize::Regular)
            .child(
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .items_center()
                    .child(
                        div()
                            .flex_none()
                            .size(px(16.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted)),
                    )
                    .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(words))
                    .child(div().flex_none().typeset(Type::Detail, window).text_color(colors.text_faint).child(detail))
                    .into_any_element(),
            )
            .into_any_element()
    })
}
