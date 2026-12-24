use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};

use crate::EDGE;
use crate::colors::colors;
use crate::dimensions::Width;
use crate::hand::Hand as _;
use crate::heights::RowSize;
use crate::icon_sizes::{IconSize, IconSizing as _};
use crate::menus::{Menu, RightClickMenu as _};
use crate::shape::{Corner, Shaped as _};
use crate::space::Space;
use crate::theme::{CHOSEN, PRESSED, UNDER_POINTER};
use crate::tooltips::{Tooltipped as _, shown_above};
use crate::typography::{Type, Typeset as _};

/// Space around a list of individually rounded targets.
pub const ROWS_INSET: Space = Space::XSmall;

pub fn list_row(id: impl Into<ElementId>, size: RowSize) -> ListRow {
    ListRow {
        id: id.into(),
        size,
        chosen: false,
        off: false,
        layout: Layout::Single,
        highlighted: false,
        indent: px(0.0),
        end: End::Nothing,
        role: None,
        focus: None,
        tooltip: None,
        on_click: None,
        on_hover: None,
        on_press: None,
        on_let_go: None,
        on_let_go_outside: None,
        menu: None,
        children: Vec::new(),
    }
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnHover = Box<dyn Fn(&bool, &mut Window, &mut App)>;
type OnPress = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
type OnLetGo = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App)>;
type BuildMenu = Rc<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Nothing,
    Chevron,
}

#[derive(Clone, Copy)]
enum Layout {
    Single,
    Wrap,
    Table,
    Framed { first: bool, last: bool },
}

#[derive(IntoElement)]
#[must_use]
pub struct ListRow {
    id: ElementId,
    size: RowSize,
    chosen: bool,
    off: bool,
    layout: Layout,
    highlighted: bool,
    indent: Pixels,
    end: End,
    role: Option<(Role, SharedString)>,
    focus: Option<FocusHandle>,
    tooltip: Option<(SharedString, Option<Box<dyn Action>>)>,
    on_click: Option<OnClick>,
    on_hover: Option<OnHover>,
    on_press: Option<OnPress>,
    on_let_go: Option<OnLetGo>,
    on_let_go_outside: Option<OnLetGo>,
    menu: Option<BuildMenu>,
    children: Vec<AnyElement>,
}

impl ListRow {
    /// The cells supply the height and padding. The bottom divider counts towards the row height.
    pub fn table_row(mut self) -> Self {
        self.layout = Layout::Table;
        self
    }

    /// A single column of actions shares the frame's outer corners.
    pub fn framed_row(mut self, first: bool, last: bool) -> Self {
        self.layout = Layout::Framed { first, last };
        self
    }

    /// Show the pointer state on several examples in the same window.
    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// Lets the row grow taller as what it holds wraps: it's at least its size's height, with its room above and below
    /// what it holds, and what it holds at its top.
    pub fn wraps(mut self) -> Self {
        self.layout = Layout::Wrap;
        self
    }

    pub fn indent(mut self, indent: Pixels) -> Self {
        self.indent = indent;
        self
    }

    /// It opens another screen, so a compact layout has a chevron at its end, after what it holds. A wider one
    /// shows what it opens beside the list, and has none.
    pub fn opens(mut self) -> Self {
        self.end = End::Chevron;
        self
    }

    /// `label` is what assistive apps call it, and they say whether it's chosen.
    pub fn listed(mut self, label: impl Into<SharedString>) -> Self {
        self.role = Some((Role::ListBoxOption, label.into()));
        self
    }

    /// `label` is what assistive apps call it.
    pub fn link(mut self, label: impl Into<SharedString>) -> Self {
        self.role = Some((Role::Link, label.into()));
        self
    }

    /// `label` is what assistive apps call it.
    pub fn button(mut self, label: impl Into<SharedString>) -> Self {
        self.role = Some((Role::Button, label.into()));
        self
    }

    /// A row on the tab path can share its focus with the view it opens.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Where its words are cut short. A row that tracks its focus shows them above itself when it's reached with the
    /// keyboard too.
    pub fn tooltip(mut self, words: impl Into<SharedString>) -> Self {
        self.tooltip = Some((words.into(), None));
        self
    }

    pub fn tooltip_with_action(mut self, words: impl Into<SharedString>, action: &dyn Action) -> Self {
        self.tooltip = Some((words.into(), Some(action.boxed_clone())));
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }

    /// `true` as the pointer comes onto it, and `false` as it leaves.
    pub fn on_hover(mut self, on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(on_hover));
        self
    }

    /// Runs as the pointer goes down on the row, before it's let go.
    pub fn on_press(mut self, on_press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Box::new(on_press));
        self
    }

    /// Wherever the press started.
    pub fn on_let_go(mut self, on_let_go: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_let_go = Some(Box::new(on_let_go));
        self
    }

    pub fn on_let_go_outside(mut self, on_let_go: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_let_go_outside = Some(Box::new(on_let_go));
        self
    }

    pub fn right_click_menu(mut self, build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(build));
        self
    }
}

impl ParentElement for ListRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A little more in a large row, which is a table's, so its parts read apart across a wide pane.
fn room(size: RowSize) -> Space {
    match size {
        RowSize::Small | RowSize::Regular => Space::Small,
        RowSize::Large => Space::Medium,
    }
}

impl ListRow {
    fn container(&self, window: &Window, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
        let row = h_flex().id(self.id.clone()).relative().flex_none().w_full();
        let room = room(self.size);
        let colors = colors(cx);
        let (top, bottom, inset) = match self.layout {
            Layout::Single | Layout::Wrap => {
                let row = row.pl(room.size() + self.indent).pr(room).gap(room).corners(Corner::Control);
                return if matches!(self.layout, Layout::Wrap) {
                    row.min_h(self.size.height(window)).py(room).items_start()
                } else {
                    row.h(self.size.height(window))
                };
            }
            Layout::Table => (true, true, px(0.0)),
            Layout::Framed { first, last } => (!first, !last, room.size() + ROWS_INSET.size()),
        };
        let radius = Corner::Card.radius() - EDGE;
        let mut row = row.group("divided-row");
        if matches!(self.layout, Layout::Framed { .. }) {
            row = row
                .h(self.size.height(window) + ROWS_INSET.size() * 2.0 + if bottom { EDGE } else { px(0.0) })
                .px(inset)
                .when(!top, |r| r.rounded_t(radius))
                .when(!bottom, |r| r.rounded_b(radius));
        }
        // Each row draws the line below it. Cover the preceding row’s line as well on hover.
        if top && !self.off {
            let base = if inset == px(0.0) { colors.pane } else { colors.inset };
            let cover = div()
                .absolute()
                .left_0()
                .right_0()
                .top(-EDGE)
                .h(EDGE)
                .bg(base)
                .child(
                    div()
                        .id("divider-fill")
                        .size_full()
                        .bg(UNDER_POINTER.of(colors.text))
                        .when(self.on_click.is_some(), |d| {
                            d.group_active("divided-row", |d| d.bg(PRESSED.of(colors.text)))
                        }),
                )
                .when(!self.highlighted, |d| d.invisible().group_hover("divided-row", Styled::visible));
            row = row.child(cover);
        }
        if bottom {
            let line = div()
                .absolute()
                .left(inset)
                .right(inset)
                .bottom_0()
                .h(EDGE)
                .bg(colors.edge)
                .when(!self.off, |line| line.group_hover("divided-row", Styled::invisible));
            row = row.pb(EDGE).when(!self.highlighted || self.off, |r| r.child(line));
        }

        row
    }
}

impl RenderOnce for ListRow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (on, clickable) = (!self.off, self.on_click.is_some() && !self.off);
        let reached = window.last_input_was_keyboard() && self.focus.as_ref().is_some_and(|f| f.is_focused(window));
        let above = self.tooltip.take_if(|_| clickable && reached);
        let above = above.map(|(words, _)| shown_above(words, window, cx).left(self.indent));
        let colors = colors(cx);
        let drawn = self
            .container(window, cx)
            .test_support()
            .typeset(Type::Body, window)
            .hand_while(clickable)
            .when(self.highlighted && on, |row| row.bg(UNDER_POINTER.of(colors.text)))
            .when(self.chosen, |row| row.bg(CHOSEN.of(colors.text)))
            .when(!self.chosen && on, |row| row.hover(|row| row.bg(UNDER_POINTER.of(colors.text))))
            .when(clickable, |row| row.active(|row| row.bg(PRESSED.of(colors.text))))
            .when_some(self.focus.filter(|_| clickable), |row, focus| {
                row.track_focus(&focus).focus_visible(|style| style.shadow(vec![crate::surfaces::line(colors.brand)]))
            })
            .when_some(self.role, |row, (role, label)| {
                let row = row.role(role).aria_label(label);
                if role == Role::ListBoxOption { row.aria_selected(self.chosen) } else { row }
            })
            .when_some(self.tooltip, |row, (words, action)| match action {
                Some(action) if on => row.says_with_action(words, action, window),
                _ => row.says(words, window),
            })
            .when_some(self.on_click.filter(|_| on), |row, on_click| {
                row.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .when_some(self.on_hover, |row, on_hover| row.on_hover(on_hover))
            .when_some(self.on_press, |row, on_press| row.on_mouse_down(MouseButton::Left, on_press))
            .when_some(self.on_let_go, |row, on_let_go| row.on_mouse_up(MouseButton::Left, on_let_go))
            .when_some(self.on_let_go_outside, |row, on_let_go| row.on_mouse_up_out(MouseButton::Left, on_let_go))
            .children(self.children)
            .children(above)
            .when(self.end == End::Chevron && Width::of(window) == Width::Compact, |row| {
                let chevron =
                    Icon::new(IconName::ChevronRight).sized(IconSize::Regular, window).text_color(colors.text_faint);
                row.child(div().flex_none().ml_auto().child(chevron))
            })
            .a11y_disabled(self.off);
        // On what holds the row, since the menu is a child of what it's on, set apart from the rest, and the row's
        // gap would count it as one of what's in the row.
        match self.menu {
            Some(build) => div()
                .flex_none()
                .w_full()
                .child(drawn)
                .right_click_menu(move |menu, window, cx| build(menu, window, cx), window)
                .into_any_element(),
            None => drawn.into_any_element(),
        }
    }
}

/// The leading checkbox of a row where several choices can be made.
pub fn checkbox(checked: bool, window: &Window, cx: &App) -> gpui_kit::AnyElement {
    let c = colors(cx);
    let s = crate::surfaces(cx);
    let (fill, edge) = if checked { (s.checked, s.checked) } else { (c.inset, c.control_edge) };
    checkbox_on(fill, edge, checked.then_some(s.on_light), window)
}

fn checkbox_on(
    fill: gpui_kit::Hsla,
    edge: gpui_kit::Hsla,
    check: Option<gpui_kit::Hsla>,
    window: &Window,
) -> gpui_kit::AnyElement {
    use gpui_kit::assets::IconName as Lucide;
    use gpui_kit::component::Icon;

    use crate::{Corner, EDGE, IconSize, IconSizing as _, Shaped as _};
    div()
        .flex_none()
        .size(gpui_kit::px(16.0))
        .flex()
        .items_center()
        .justify_center()
        .corners(Corner::InlineControl)
        .border(EDGE)
        .border_color(edge)
        .bg(fill)
        .children(check.map(|ink| Icon::new(Lucide::Check).sized(IconSize::Small, window).text_color(ink)))
        .into_any_element()
}
