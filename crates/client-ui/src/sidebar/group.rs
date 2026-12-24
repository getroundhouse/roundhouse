use std::f32::consts::FRAC_PI_2;

use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, radians,
};
use look::{Corner, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Type, Typeset as _};

/// Every place's row in the sidebar. The list places each line by its size, so what's drawn takes it from here too.
pub const ROW_SIZE: RowSize = RowSize::Regular;
pub const HEADING_SIZE: RowSize = RowSize::Small;
pub const ROW_PAD: Space = Space::Small;

/// The heading of a project or one of the person's sections, whose rows fold away under it.
pub struct GroupHeading {
    /// Names its element, and what the pointer is over for its chevron to show.
    pub id: SharedString,
    pub name: SharedString,
    pub icon: Option<Icon>,
    /// How many workspaces folded away in it need a look. Any brighten its name.
    pub attention: usize,
    /// `None` with nothing to fold away.
    pub fold: Option<Folds>,
}

#[derive(Clone, Copy)]
pub struct Folds {
    pub collapsed: bool,
    /// Runs from zero when folded to one when open.
    pub out: f32,
}

impl GroupHeading {
    pub fn draw(self, plus: AnyElement, window: &Window, cx: &App) -> Stateful<Div> {
        let Self { id, name, icon, attention, fold } = self;
        let colors = look::colors(cx);
        let label = div()
            .min_w_0()
            .truncate()
            .typeset(Type::Body, window)
            .emphasis()
            .text_color(if attention > 0 { colors.text } else { colors.text_muted })
            .child(name.clone());
        let chevron = fold.map(|fold| chevron(fold, id.clone(), colors.text_faint, window));
        let count = (attention > 0).then(|| needing_a_look(&id, attention));
        h_flex()
            .id(ElementId::Name(id.clone()))
            .group(id)
            .when_some(fold, |row, fold| row.role(Role::Button).aria_label(name).aria_expanded(!fold.collapsed))
            .w_full()
            .h(ROW_SIZE.height(window))
            .px(ROW_PAD)
            .gap(Space::Small)
            .corners(Corner::Control)
            .children(icon.map(|icon| icon.sized(IconSize::Large, window).text_color(colors.text_faint)))
            .child(h_flex().flex_1().min_w_0().gap(Space::XSmall).child(label).children(chevron))
            .children(count)
            .child(plus)
    }
}

fn needing_a_look(group: &str, count: usize) -> look::Count {
    let says = if count == 1 { "1 workspace needs a look".into() } else { format!("{count} workspaces need a look") };
    look::count(look::CountKind::NeedsALook, count).said(ElementId::Name(format!("needs-a-look-{group}").into()), says)
}

/// A folded heading keeps its chevron so it can't be mistaken for an empty group.
fn chevron(Folds { collapsed, out }: Folds, group: SharedString, color: Hsla, window: &Window) -> Div {
    let chevron = Icon::new(IconName::ChevronRight).sized(IconSize::Regular, window).text_color(color);
    let chevron = div().flex_none().child(chevron.rotate(radians(FRAC_PI_2 * out)));
    if collapsed { chevron } else { chevron.invisible().group_hover(group, Styled::visible) }
}

/// The heading of a group the app makes, such as Pinned or Today, which doesn't fold.
pub fn automatic_heading(label: &'static str, window: &Window, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(ElementId::Name(format!("group-{label}").into()))
        .role(Role::Heading)
        .aria_label(label)
        .h(HEADING_SIZE.height(window))
        .flex()
        .items_center()
        .px(ROW_PAD)
        .typeset(Type::Detail, window)
        .emphasis()
        .text_color(look::colors(cx).text_muted)
        .child(label)
        .test_support()
}

pub fn empty_project(window: &Window, cx: &App) -> Div {
    div()
        .px(Space::Small)
        .pb(Space::Small)
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child("No workspaces yet. Each one is a separate copy of the project for one piece of work.")
}
