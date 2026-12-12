//! A list to pick several from, set into a dialog as the composer is set into the pane: a search, rows that each have
//! a checkbox, and rows under a rule that bring in what the list doesn't hold. And a choice of one from a few.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ObservedElement;
use gpui_kit::component::input::InputState;
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::{Icon, IconName, Selectable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, AppContext as _, Div, InteractiveElement, Interactivity, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Stateful, StatefulInteractiveElement as _, StyleRefinement, Styled, TestSupportExt as _, Window, div,
    px,
};

use super::Undecided;
use crate::{
    ControlSize, Corner, EDGE, FieldKind, IconSize, IconSizing as _, ROWS_INSET, RowSize, Shaped as _, Space, Type,
    Typeset as _, colors,
};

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

/// A row to pick: its checkbox, its name, and a quiet detail at its end.
pub fn pick_row(checked: bool, name: impl Into<SharedString>, detail: impl Into<SharedString>) -> Undecided {
    let (name, detail) = (name.into(), detail.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        crate::list_row(SharedString::from(format!("pick-{name}")), RowSize::Regular)
            .child(
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .items_center()
                    .child(checkbox(checked))
                    .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(name))
                    .child(div().flex_none().typeset(Type::Detail, window).text_color(colors.text_faint).child(detail))
                    .into_any_element(),
            )
            .into_any_element()
    })
}

/// What stands for a row's owner beside its name.
#[derive(Clone)]
pub enum Pictured {
    /// A made-up picture for the owner, as its picture on its git host would be: the same for each of its rows.
    Owner(SharedString),
    /// The owner's first letter, which needs nothing fetched.
    Initial(SharedString),
    /// An icon, for a row that has no owner.
    Icon(Lucide),
    /// An icon in the colour of what's added, for what doesn't exist yet and is made with the rest.
    Makes(Lucide),
}

/// How a row says its repository doesn't exist yet and is made when the rest is added.
#[derive(Clone, Copy, PartialEq)]
pub enum Made {
    /// It exists already.
    No,
    /// A word after its name, in the colour of what's added.
    Word,
    /// A mark on the corner of its picture, in the colour of what's added.
    Corner,
}

const TILE: gpui_kit::Pixels = px(20.0);

fn made_word(window: &Window, cx: &App) -> gpui_kit::AnyElement {
    let added = colors(cx).added;
    div()
        .flex_none()
        .h(px(18.0))
        .px(Space::Small)
        .flex()
        .items_center()
        .corners(Corner::Control)
        .bg(crate::colors::Strength::Soft.of(added))
        .typeset(Type::Detail, window)
        .text_color(added)
        .child("New")
        .into_any_element()
}

fn made_corner(picture: gpui_kit::AnyElement, cx: &App) -> gpui_kit::AnyElement {
    let colors = colors(cx);
    let bar = |wide: f32, tall: f32| div().absolute().w(px(wide)).h(px(tall)).bg(colors.inset);
    let mark = div()
        .absolute()
        .right(px(-5.0))
        .bottom(px(-5.0))
        .size(px(13.0))
        .rounded_full()
        .border(px(1.5))
        .border_color(colors.inset)
        .bg(colors.added)
        .flex()
        .items_center()
        .justify_center()
        .child(bar(6.0, 1.5))
        .child(bar(1.5, 6.0));
    div().relative().flex_none().size(TILE).child(picture).child(mark).into_any_element()
}

fn picture(pictured: &Pictured, window: &Window, cx: &App) -> gpui_kit::AnyElement {
    let colors = colors(cx);
    let tile = div().flex_none().size(TILE).flex().items_center().justify_center().rounded(px(5.0)).overflow_hidden();
    match pictured {
        Pictured::Makes(icon) => tile
            .child(Icon::new(icon.clone()).sized(IconSize::Large, window).text_color(colors.added))
            .into_any_element(),
        Pictured::Icon(icon) => tile
            .child(Icon::new(icon.clone()).sized(IconSize::Large, window).text_color(colors.text_muted))
            .into_any_element(),
        Pictured::Initial(owner) => {
            let letter = owner.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
            tile.bg(colors.raised)
                .border(EDGE)
                .border_color(colors.control_edge)
                .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(letter))
                .into_any_element()
        }
        Pictured::Owner(owner) => {
            // Five cells a side, mirrored, from the owner's name, so each owner has its own and keeps it.
            let seed = owner.bytes().fold(7u32, |seed, byte| seed.wrapping_mul(31).wrapping_add(u32::from(byte)));
            let inks =
                [gpui_kit::rgb(0x5b8def), gpui_kit::rgb(0x4fb286), gpui_kit::rgb(0xd9903d), gpui_kit::rgb(0xb07ad6)];
            let ink = inks[(seed % 4) as usize];
            let rows = (0..5u32).map(|row| {
                h_flex().children((0..5u32).map(move |column| {
                    let half = if column > 2 { 4 - column } else { column };
                    let on = (seed >> (row * 3 + half)) & 1 == 1;
                    let cell = div().size(px(3.0));
                    if on { cell.bg(ink) } else { cell }
                }))
            });
            tile.bg(gpui_kit::rgb(0xe9e4df)).child(v_flex().children(rows)).into_any_element()
        }
    }
}

/// A row to pick, with a picture between its checkbox and its name.
pub fn pictured_row(
    checked: bool,
    pictured: Pictured,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    made: Made,
) -> Undecided {
    let (name, detail) = (name.into(), detail.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        crate::list_row(SharedString::from(format!("pick-{name}")), RowSize::Regular)
            .child(
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .items_center()
                    .child(checkbox(checked))
                    .child(match made {
                        Made::Corner => made_corner(picture(&pictured, window, cx), cx),
                        Made::No | Made::Word => picture(&pictured, window, cx),
                    })
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(Space::Small)
                            .items_center()
                            .child(div().min_w_0().truncate().typeset(Type::Body, window).child(name))
                            .children((made == Made::Word).then(|| made_word(window, cx))),
                    )
                    .child(div().flex_none().typeset(Type::Detail, window).text_color(colors.text_faint).child(detail))
                    .into_any_element(),
            )
            .into_any_element()
    })
}

/// What a row in the project says at its end.
#[derive(Clone)]
pub struct Ends {
    /// Where its files are on this computer, or that they're kept for you.
    pub place: SharedString,
    /// Whether the place is a choice, which opens from it.
    pub opens: bool,
    /// Whether its repository is linked to one on GitHub.
    pub linked: bool,
}

/// A row to pick that says, once it's ticked, where it is and whether it's linked to GitHub, each in its own place
/// at the row's end.
pub fn said_row(
    checked: bool,
    pictured: Pictured,
    name: impl Into<SharedString>,
    made: Made,
    ends: Option<Ends>,
) -> Undecided {
    let name = name.into();
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let ends = ends.clone().map(|ends| {
            let opens = ends
                .opens
                .then(|| Icon::new(IconName::ChevronDown).sized(IconSize::Small, window).text_color(colors.text_faint));
            let linked = div().flex_none().size(px(16.0)).flex().items_center().justify_center().children(
                ends.linked
                    .then(|| Icon::new(Lucide::Github).sized(IconSize::Regular, window).text_color(colors.text_muted)),
            );
            h_flex()
                .flex_none()
                .gap(Space::Small)
                .items_center()
                .child(
                    h_flex()
                        .gap(Space::XSmall)
                        .items_center()
                        .child(div().typeset(Type::Detail, window).text_color(colors.text_faint).child(ends.place))
                        .children(opens),
                )
                .child(linked)
        });
        crate::list_row(SharedString::from(format!("pick-{name}")), RowSize::Regular)
            .child(
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .items_center()
                    .child(checkbox(checked))
                    .child(picture(&pictured, window, cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(Space::Small)
                            .items_center()
                            .child(div().min_w_0().truncate().typeset(Type::Body, window).child(name.clone()))
                            .children((made == Made::Word).then(|| made_word(window, cx))),
                    )
                    .children(ends)
                    .into_any_element(),
            )
            .into_any_element()
    })
}

/// A row to pick that keeps its end for one mark: whether its repository is linked to GitHub. Where it is on this
/// computer is under its name, if it's given.
pub fn plain_row(
    checked: bool,
    pictured: Pictured,
    name: impl Into<SharedString>,
    under: Option<SharedString>,
    over: Option<SharedString>,
    linked: bool,
) -> Undecided {
    let name = name.into();
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let two = under.is_some();
        // Where it is, shown at the row's end only while the pointer is over the row, so no row moves.
        let group = SharedString::from(format!("row-{name}"));
        let over = over.clone().map(|over| {
            div()
                .flex_none()
                .invisible()
                .group_hover(group.clone(), |shown| shown.visible())
                .typeset(Type::Detail, window)
                .text_color(colors.text_faint)
                .child(over)
        });
        let under = under
            .clone()
            .map(|under| div().truncate().typeset(Type::Detail, window).text_color(colors.text_faint).child(under));
        let linked = div().flex_none().size(px(16.0)).flex().items_center().justify_center().children(
            linked.then(|| Icon::new(Lucide::Github).sized(IconSize::Regular, window).text_color(colors.text_muted)),
        );
        let row = crate::list_row(SharedString::from(format!("pick-{name}")), RowSize::Regular);
        let row = if two { row.wraps() } else { row };
        row.child(
            h_flex()
                .group(group)
                .w_full()
                .gap(Space::Small)
                .items_center()
                .child(checkbox(checked))
                .child(picture(&pictured, window, cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().typeset(Type::Body, window).child(name.clone()))
                        .children(under),
                )
                .children(over)
                .child(linked)
                .into_any_element(),
        )
        .into_any_element()
    })
}

/// What's in a project row's first place.
#[derive(Clone, Copy, PartialEq)]
pub enum Slot {
    /// A checkbox, while the row can still be ticked or not.
    Box(bool),
    /// It's being brought in.
    Working,
    /// It's in.
    Done,
    /// A mark that takes the row out, for a row that isn't in a list to be ticked from.
    Remove,
    /// It's in the project, said by a tick with no box, where something else takes it out.
    In,
    /// A ticked box that's a cross while the pointer is over the row, for a row that can only be taken out.
    BoxThenCross,
    /// A tick with no box that's a cross while the pointer is over the row.
    TickThenCross,
}

/// What a row of the list a project is made from shows.
#[derive(Clone)]
pub struct Says {
    pub slot: Slot,
    pub pictured: Pictured,
    pub name: SharedString,
    /// Where it is, shown at the row's end only while the pointer is over the row, so no row moves.
    pub over: Option<SharedString>,
    /// Why it couldn't be brought in, under its name.
    pub failed: Option<SharedString>,
    /// Whether its repository is linked to one on GitHub, which GitHub's mark at its end says.
    pub linked: bool,
    /// Why it couldn't be brought in, said by a mark at its end and by the row's tooltip, so the row keeps its height.
    pub alert: Option<SharedString>,
    /// What it can't do as it is, said by a quieter mark where GitHub's would be and by the row's tooltip.
    pub warns: Option<SharedString>,
    /// A mark at its end takes it out, shown while the pointer is over the row.
    pub removes: bool,
    /// A mark at its end opens it to be changed, shown while the pointer is over the row.
    pub edits: bool,
    /// What a click on the row does, where a build of the design is tried out.
    pub clicked: Option<Does>,
    /// What a click on the mark that changes it does.
    pub changed: Option<Does>,
}

/// What a click does, in a build of the design that's tried out.
pub type Does = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// A row of the list a project is made from.
pub fn project_row(says: Says) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let Says { slot, pictured, name, over, failed, linked, alert, warns, removes, edits, clicked, changed } =
            says.clone();
        let group = SharedString::from(format!("row-{name}"));
        let mark = |icon: Icon, color| {
            div().flex_none().size(px(16.0)).flex().items_center().justify_center().child(icon.text_color(color))
        };
        // A row whose box becomes a cross is taken out by a click on the cross alone, so a click elsewhere on it
        // does nothing.
        let on_cross = matches!(slot, Slot::BoxThenCross | Slot::TickThenCross);
        let (clicked, out) = if on_cross { (None, clicked) } else { (clicked, None) };
        let first =
            match slot {
                Slot::Box(checked) => checkbox(checked).into_any_element(),
                Slot::Working => {
                    mark(Icon::new(IconName::LoaderCircle).sized(IconSize::Regular, window), colors.text_muted)
                        .into_any_element()
                }
                Slot::Done => {
                    mark(Icon::new(Lucide::Check).sized(IconSize::Regular, window), colors.done).into_any_element()
                }
                Slot::Remove => mark(Icon::new(IconName::Close).sized(IconSize::Regular, window), colors.text_muted)
                    .into_any_element(),
                Slot::In => mark(Icon::new(Lucide::Check).sized(IconSize::Regular, window), colors.text_muted)
                    .into_any_element(),
                Slot::BoxThenCross | Slot::TickThenCross => {
                    let cross = mark(Icon::new(IconName::Close).sized(IconSize::Regular, window), colors.text_muted);
                    let rest = if slot == Slot::BoxThenCross {
                        checkbox(true).into_any_element()
                    } else {
                        mark(Icon::new(Lucide::Check).sized(IconSize::Regular, window), colors.text_muted)
                            .into_any_element()
                    };
                    div()
                        .id(SharedString::from(format!("out-{name}")))
                        .when_some(out, |cross, out| {
                            cross.cursor_pointer().on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                out(window, cx);
                            })
                        })
                        .relative()
                        .flex_none()
                        .size(px(16.0))
                        .child(div().group_hover(group.clone(), |rest| rest.invisible()).child(rest))
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .invisible()
                                .group_hover(group.clone(), |cross| cross.visible())
                                .child(cross),
                        )
                        .test_support()
                        .into_any_element()
                }
            };
        let over = over.map(|over| {
            div()
                .flex_none()
                .invisible()
                .group_hover(group.clone(), |shown| shown.visible())
                .typeset(Type::Detail, window)
                .text_color(colors.text_faint)
                .child(over)
        });
        let wraps = failed.is_some();
        let failed = failed.map(|why| div().typeset(Type::Detail, window).text_color(colors.error).child(why));
        let at_end = if linked {
            Some(Icon::new(Lucide::Github).sized(IconSize::Regular, window).text_color(colors.text_muted))
        } else {
            warns
                .is_some()
                .then(|| Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(colors.warning))
        };
        let linked = div().flex_none().size(px(16.0)).flex().items_center().justify_center().children(at_end);
        let row = crate::list_row(SharedString::from(format!("pick-{name}")), RowSize::Regular);
        let row = if wraps { row.wraps() } else { row };
        let row = match clicked {
            Some(clicked) => row.on_click(move |_, window, cx| clicked(window, cx)),
            None => row,
        };
        let edits = edits.then(|| {
            div()
                .id(SharedString::from(format!("change-{name}")))
                .when_some(changed, |mark, changed| {
                    mark.cursor_pointer().on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        changed(window, cx);
                    })
                })
                .flex_none()
                .size(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .invisible()
                .group_hover(group.clone(), |shown| shown.visible())
                .child(Icon::new(Lucide::Pencil).sized(IconSize::Regular, window).text_color(colors.text_muted))
                .test_support()
        });
        let removes = removes.then(|| {
            div()
                .flex_none()
                .size(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .invisible()
                .group_hover(group.clone(), |shown| shown.visible())
                .child(Icon::new(IconName::Close).sized(IconSize::Regular, window).text_color(colors.text_muted))
        });
        let row = match alert.as_ref().or(warns.as_ref()) {
            Some(why) => row.tooltip(why.clone()),
            None => row,
        };
        let alert = alert.map(|_| {
            div()
                .flex_none()
                .size(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(IconName::CircleX).sized(IconSize::Regular, window).text_color(colors.error))
        });
        row.child(
            h_flex()
                .group(group)
                .w_full()
                .gap(Space::Small)
                .items_center()
                .child(first)
                .child(picture(&pictured, window, cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().typeset(Type::Body, window).child(name))
                        .children(failed),
                )
                .children(over)
                .children(edits)
                .children(removes)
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
    project_row(Says {
        slot,
        pictured,
        name: name.into(),
        over: None,
        failed: None,
        linked,
        alert: None,
        warns: None,
        removes: false,
        edits: false,
        clicked: None,
        changed: None,
    })
}

/// A row of that list that couldn't be brought in, which says why under its name.
pub fn row_failed(pictured: Pictured, name: &'static str, why: &'static str, linked: bool) -> Undecided {
    project_row(Says {
        slot: Slot::Box(true),
        pictured,
        name: name.into(),
        over: None,
        failed: None,
        linked,
        alert: Some(why.into()),
        warns: None,
        removes: false,
        edits: false,
        clicked: None,
        changed: None,
    })
}

/// A quiet line under a list or a field that says a choice already made, with what changes it after it.
pub fn said_line(words: impl Into<SharedString>, change: Option<gpui_kit::AnyElement>) -> Undecided {
    let words = words.into();
    Undecided::new(move |window, cx| {
        let faint = colors(cx).text_faint;
        h_flex()
            .w_full()
            .gap(Space::XSmall)
            .items_center()
            // It wraps where it's longer than the dialog is wide, with what changes it at its end.
            .child(div().min_w_0().typeset(Type::Detail, window).text_color(faint).child(words))
            .children(change.map(|change| div().flex_none().child(change)))
            .into_any_element()
    })
}

/// A row that isn't picked from: it has an icon where a checkbox would be, and does something, such as opening a step.
pub fn doing_row(icon: Lucide, words: impl Into<SharedString>, detail: impl Into<SharedString>) -> Undecided {
    doing(icon, words, detail, None)
}

/// A [`doing_row`] that does `clicked`, in a build of the design that's tried out.
pub fn doing_row_that(icon: Lucide, words: impl Into<SharedString>, clicked: Does) -> Undecided {
    doing(icon, words, "", Some(clicked))
}

fn doing(
    icon: Lucide,
    words: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    clicked: Option<Does>,
) -> Undecided {
    let (words, detail) = (words.into(), detail.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let row = crate::list_row(SharedString::from(format!("do-{words}")), RowSize::Regular);
        let row = match clicked {
            Some(clicked) => row.on_click(move |_, window, cx| clicked(window, cx)),
            None => row,
        };
        row.child(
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

/// How a row of what the list holds stands.
#[derive(Clone, Copy, PartialEq)]
pub enum Held {
    /// It's waiting to be added, and can be taken out.
    Waiting,
    /// It's been brought in.
    Done,
    /// It couldn't be brought in, which its detail says.
    Failed,
}

/// A row for what the list holds already: its icon, its name, a quiet detail, and at its end the mark that takes it
/// out. It isn't in a well, since it's the dialog's own and isn't picked from.
pub fn held_row(icon: Lucide, name: impl Into<SharedString>, detail: impl Into<SharedString>, held: Held) -> Undecided {
    let (name, detail) = (name.into(), detail.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let said = if held == Held::Failed { colors.error } else { colors.text_faint };
        let end = match held {
            Held::Done => Icon::new(Lucide::Check).sized(IconSize::Regular, window).text_color(colors.text_faint),
            Held::Waiting | Held::Failed => {
                Icon::new(IconName::Close).sized(IconSize::Regular, window).text_color(colors.text_faint)
            }
        };
        h_flex()
            .id(SharedString::from(format!("held-{name}")))
            .test_support()
            .w_full()
            .h(RowSize::Large.height(window))
            .gap(Space::Small)
            .items_center()
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(name))
            .child(div().flex_none().typeset(Type::Detail, window).text_color(said).child(detail))
            .child(end)
            .into_any_element()
    })
}

/// The last of a list's held rows, which adds another.
pub fn adding_row(words: impl Into<SharedString>) -> Undecided {
    let words = words.into();
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        h_flex()
            .id("held-add")
            .test_support()
            .w_full()
            .h(RowSize::Large.height(window))
            .gap(Space::Small)
            .items_center()
            .child(Icon::new(Lucide::Plus).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(div().flex_1().typeset(Type::Body, window).text_color(colors.text_muted).child(words))
            .into_any_element()
    })
}

/// A quiet line under a list that says a choice already made for it, with the mark that changes it.
pub fn chosen_line(id: impl Into<SharedString>, words: impl Into<SharedString>, changes: bool) -> Undecided {
    let (id, words) = (id.into(), words.into());
    Undecided::new(move |window, cx| {
        let faint = colors(cx).text_faint;
        let change = changes.then(|| {
            crate::icon_button(id.clone(), crate::ButtonKind::Borderless, ControlSize::Small, IconName::Settings)
        });
        h_flex()
            .w_full()
            .gap(Space::XSmall)
            .items_center()
            .child(div().typeset(Type::Detail, window).text_color(faint).child(words.clone()))
            .children(change)
            .into_any_element()
    })
}

/// The rows of what the list holds, with a rule over each and under the last.
pub fn held_rows(rows: impl IntoIterator<Item = Undecided>) -> Undecided {
    let rows: Vec<Undecided> = rows.into_iter().collect();
    Undecided::new(move |_, cx| {
        let edge = colors(cx).edge;
        v_flex()
            .w_full()
            .border_b(EDGE)
            .border_color(edge)
            .children(rows.into_iter().map(|row| div().w_full().border_t(EDGE).border_color(edge).child(row)))
            .into_any_element()
    })
}

/// The search at the top of a well, with no box of its own.
pub fn search_row(placeholder: impl Into<SharedString>) -> Undecided {
    let placeholder = placeholder.into();
    Undecided::new(move |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        searching(crate::field("well-search", &input, FieldKind::Bare, ControlSize::Large).icon(IconName::Search))
            .into_any_element()
    })
}

/// A search field's row in a well.
pub fn searching(field: crate::Field) -> Undecided {
    // Its icon is over the rows' checkboxes, and its words over their names.
    Undecided::new(move |_, _| {
        div().w_full().py(ROWS_INSET).child(div().mx(-ROWS_INSET.size()).child(field)).into_any_element()
    })
}

/// The rule between a well's parts.
pub fn well_rule() -> Undecided {
    Undecided::new(move |_, cx| div().w_full().h(EDGE).bg(colors(cx).edge).into_any_element())
}

/// A well's rows, inset from its edge as a list's are.
pub fn well_rows(rows: impl IntoIterator<Item = Undecided>) -> Undecided {
    let rows: Vec<Undecided> = rows.into_iter().collect();
    Undecided::new(move |_, _| v_flex().w_full().p(ROWS_INSET).children(rows).into_any_element())
}

/// What's set into a dialog: one edge round a search, rows and what's under a rule, so they read as one thing.
pub fn well(parts: impl IntoIterator<Item = Undecided>) -> Undecided {
    let parts: Vec<Undecided> = parts.into_iter().collect();
    Undecided::new(move |_, cx| {
        let colors = colors(cx);
        v_flex()
            .w_full()
            .overflow_hidden()
            .corners(Corner::Card)
            .border(EDGE)
            .border_color(colors.control_edge)
            .bg(colors.inset)
            .children(parts)
            .into_any_element()
    })
}

/// A control under its label, with a hint under it where there is one, as Settings' fields are.
pub fn captioned(label: impl Into<SharedString>, control: Undecided, hint: impl Into<SharedString>) -> Undecided {
    let (label, hint) = (label.into(), hint.into());
    Undecided::new(move |window, cx| {
        let faint = colors(cx).text_faint;
        let hint = (!hint.is_empty()).then(|| div().typeset(Type::Detail, window).text_color(faint).child(hint));
        v_flex()
            .w_full()
            .gap(Space::Small)
            .child(div().emphasis().child(label))
            .child(control)
            .children(hint)
            .into_any_element()
    })
}

/// A choice of one from a few, shown as a field shows what's typed: its icon and its words, and at its end the mark
/// that it opens the rest.
pub fn select(id: impl Into<SharedString>, icon: Lucide, chosen: impl Into<SharedString>) -> Undecided {
    select_opening(id, icon, chosen, |menu, _, _| menu)
}

/// A [`select`] with its menu, which `build` makes. It's as wide as this when it's given this one's width.
pub fn select_opening(
    id: impl Into<SharedString>,
    icon: Lucide,
    chosen: impl Into<SharedString>,
    build: impl Fn(crate::Menu, &mut Window, &mut App) -> crate::Menu + 'static,
) -> Undecided {
    let (id, chosen) = (id.into(), chosen.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let opens = Icon::new(IconName::ChevronsUpDown).sized(IconSize::Regular, window).text_color(colors.text_faint);
        let drawn = h_flex()
            .id(id)
            .test_support()
            .w_full()
            .h(ControlSize::Large.height(window))
            // The icon is under a well's checkboxes, and the words under its rows' names.
            .px(Space::Medium)
            .gap(Space::Small)
            .corners(Corner::Control)
            .border(EDGE)
            .border_color(colors.control_edge)
            .bg(colors.inset)
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(chosen))
            .child(opens);
        Select { drawn, open: false, pressed: colors.raised_hover }
            .dropdown_menu_with_anchor(Anchor::TopLeft, crate::menu(build, window))
            .into_any_element()
    })
}

/// The kit marks it on while its menu is open. It doesn't show that, since its menu under it does.
#[derive(IntoElement)]
struct Select {
    drawn: ObservedElement<Stateful<Div>>,
    open: bool,
    pressed: gpui_kit::Hsla,
}

impl RenderOnce for Select {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let pressed = self.pressed;
        self.drawn.active(move |select| select.bg(pressed))
    }
}

impl Selectable for Select {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl DropdownMenu for Select {}

impl Styled for Select {
    fn style(&mut self) -> &mut StyleRefinement {
        self.drawn.style()
    }
}

impl InteractiveElement for Select {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.drawn.interactivity()
    }
}
