use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window, div, px, size,
};
use look::{IconSizing as _, Lined as _, Typeset as _};

use super::redraw::bring_into_sight;

pub(super) struct Place {
    focus: FocusHandle,
    reveal: Option<Reveal>,
}

enum Reveal {
    Whole,
    /// Its end, where its buttons are, once there's more at it.
    End,
}

impl Place {
    pub(super) fn opening(cx: &App) -> Place {
        Place { focus: cx.focus_handle(), reveal: Some(Reveal::Whole) }
    }

    pub(super) fn end_changed(&mut self) {
        self.reveal.get_or_insert(Reveal::End);
    }

    pub(super) fn keep_focus(&self, window: &mut Window, cx: &mut App) {
        self.give_focus(&self.focus, window, cx);
    }

    /// Gives focus to `to`, only when something in the panel has it, so keys still reach Settings as the panel goes.
    pub(super) fn give_focus(&self, to: &FocusHandle, window: &mut Window, cx: &mut App) {
        if self.focus.contains_focused(window, cx) {
            window.focus(to, cx);
        }
    }

    /// This is during a draw, so the scroll shows in the frame after, which is asked for once this one is done, since
    /// the window can't be marked for drawing again while it draws.
    pub(super) fn laid_out(&mut self, bounds: Bounds<Pixels>, scroll: &ScrollHandle, window: &mut Window) {
        let revealed = match self.reveal.take() {
            Some(Reveal::Whole) => bounds,
            Some(Reveal::End) => Bounds::new(bounds.bottom_left(), size(bounds.size.width, px(0.0))),
            None => return,
        };
        if bring_into_sight(scroll, revealed) {
            window.on_next_frame(|window, _| window.refresh());
        }
    }
}

/// Its button and Escape both close it with this, so the two can't differ.
#[derive(Clone)]
pub(super) struct Closes(Rc<Close>);

type Close = dyn Fn(&mut Window, &mut App);

impl Closes {
    pub(super) fn new(close: impl Fn(&mut Window, &mut App) + 'static) -> Closes {
        Closes(Rc::new(close))
    }

    pub(super) fn button(&self, id: &'static str, label: impl Into<SharedString>, primary: bool) -> look::Button {
        let close = self.0.clone();
        button(id, label, primary, false, move |window, cx| close(window, cx))
    }
}

/// Settings makes one for each frame, so it holds only a panel that's on screen. Where a page has two open, it holds
/// the one drawn last.
#[derive(Clone, Default)]
pub(super) struct OpenPanel(Rc<Cell<Option<Closes>>>);

impl OpenPanel {
    pub(super) fn drawn(&self, closes: &Closes) {
        self.0.set(Some(closes.clone()));
    }

    /// It's let go of as it closes, so Escape pressed again before the next frame closes Settings.
    pub(super) fn close(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(Closes(close)) = self.0.take() else { return false };
        close(window, cx);
        true
    }
}

pub(super) struct Framed {
    pub(super) title: SharedString,
    pub(super) lead: SharedString,
    pub(super) body: Option<AnyElement>,
    pub(super) refused: Option<String>,
    /// The first button is the one `closes` makes.
    pub(super) buttons: Div,
    pub(super) closes: Closes,
}

pub(super) fn framed(
    page: &'static str,
    place: &Place,
    framed: Framed,
    laid_out: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    open: &OpenPanel,
    window: &Window,
    cx: &App,
) -> AnyElement {
    open.drawn(&framed.closes);
    let refused = framed.refused.map(|refused| refusal(page, refused, window, cx));
    let heading = v_flex()
        .gap(look::Space::Small)
        .child(div().typeset(look::Type::Heading, window).child(framed.title))
        .child(said_under_the_title(page, framed.lead, window, cx));
    let card =
        v_flex().gap(look::Space::Large).child(heading).children(framed.body).children(refused).child(framed.buttons);
    div()
        .id(SharedString::from(format!("{page}-panel")))
        .track_focus(&place.focus)
        .relative()
        .child(card)
        .on_prepaint(laid_out)
        .test_support()
        .into_any_element()
}

pub(super) fn refusal(page: &'static str, refused: String, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let refused = SharedString::from(refused);
    let id = SharedString::from(format!("{page}-refused"));
    let said = div().id(id).role(Role::Alert).aria_label(refused.clone());
    said.typeset(look::Type::Body, window).text_color(look::colors(cx).error).child(refused).test_support()
}

fn said_under_the_title(page: &'static str, said: SharedString, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let id = SharedString::from(format!("{page}-panel-says"));
    let said_as = div().id(id).role(Role::Label).aria_label(said.clone());
    said_as
        .max_w(super::layout::HELP)
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child(said)
        .test_support()
}

pub(super) fn buttons() -> Div {
    h_flex().justify_end().gap(look::Space::Small)
}

pub(super) fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    off: bool,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> look::Button {
    let kind = if primary { look::ButtonKind::Main } else { look::ButtonKind::Outlined };
    look::button(id, kind, look::ControlSize::Regular, label)
        .off(off)
        .on_click(move |_: &ClickEvent, window, cx| act(window, cx))
}

pub(super) fn choices(choices: impl IntoIterator<Item = Div>, cx: &App) -> Div {
    let rows = choices.into_iter().enumerate();
    v_flex().children(rows.map(|(at, row)| row.when(at > 0, |row| row.line_over(cx))))
}

pub(super) fn choice(
    icon: Lucide,
    name: &'static str,
    beside: Option<&'static str>,
    says: impl Into<SharedString>,
    act: look::Button,
    window: &Window,
    cx: &App,
) -> Div {
    let colors = look::colors(cx);
    let icon = Icon::new(icon).sized(look::IconSize::Large, window).text_color(colors.text_muted);
    let beside =
        beside.map(|beside| div().typeset(look::Type::Detail, window).text_color(colors.text_faint).child(beside));
    let name = h_flex().items_baseline().gap(look::Space::Small).child(div().emphasis().child(name)).children(beside);
    h_flex()
        .items_start()
        .gap(look::Space::Large)
        .py(look::Space::Large)
        .child(div().flex_none().child(icon))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(look::Space::XSmall)
                .child(name)
                .child(div().text_color(colors.text_muted).child(says.into())),
        )
        .child(h_flex().flex_none().justify_end().child(act))
}
