use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::menu::PopupMenu;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Anchor, App, Context, ElementId, InteractiveElement as _, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Render, Styled as _, TestAppContext, TestSupportExt as _, Window, actions, div, point, px,
};

use super::menu::{Entry, in_order};
use super::row::Does;
use super::style::{AROUND, CORNER, ROW, ROW_CORNER};
use super::{Menu, RightClickMenu as _, menu, menu_row};
use crate::control_sizes::ControlSize;
use crate::controls::ButtonKind;
use crate::dimensions::Reach;
use crate::{Combination, DrawnFor as _, Input};

#[test]
fn a_menus_rows_are_as_tall_as_a_dialogs_buttons() {
    for reach in Reach::ALL {
        assert_eq!(ROW.height_at(reach), ControlSize::Large.height_at(reach), "{reach:?}");
    }
}

/// The kit holds a menu's style once for the whole app, with no window to ask.
#[test]
fn a_menus_rows_and_icons_are_sized_for_the_reach_the_app_gives() {
    let colors = crate::colors::Colors::dark();
    for reach in Reach::ALL {
        let style = super::style(&colors, reach);

        assert_eq!(style.item_height, Some(ROW.height_at(reach)), "{reach:?}");
        let icon = gpui_kit::component::Size::Size(ROW.icon_with_words().size_at(reach));
        assert_eq!(style.icon_size, Some(icon), "{reach:?}");
    }
    assert_ne!(ROW.height_at(Reach::Desk), ROW.height_at(Reach::Handheld));
}

#[test]
fn a_rows_corners_sit_evenly_inside_the_menus() {
    assert_eq!(CORNER.radius() - AROUND.size(), ROW_CORNER.radius());
}

#[test]
fn the_row_under_the_pointer_is_washed_as_a_borderless_button_is() {
    let colors = crate::colors::Colors::dark();
    let style = super::style(&colors, Reach::Desk);
    let button = crate::theme::kit_colors(&colors)
        .into_iter()
        .find(|(key, _)| *key == "button.ghost.hover.background")
        .map(|(_, value)| value);
    assert_eq!(style.hover.map(crate::theme::hex), button);
}

#[test]
fn the_specs_table_has_every_kind_of_note_in_order() {
    let table: Vec<[String; 1]> = crate::spec_table::rows("**Every kind of note at a menu's row's end, by its name.**");

    let kinds: Vec<[String; 1]> = super::NoteKind::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(table, kinds, "docs/spec/components.md's table of kinds of note, against crates/look/src/menus");
}

#[test]
fn under_touch_the_rows_that_copy_come_first_and_with_a_pointer_stay_where_theyre_put() {
    let link = || {
        let (open, copy, go) = (menu_row("Open on GitHub"), menu_row("Copy link").copies(), menu_row("Go to it"));
        vec![Entry::Row(Box::new(open)), Entry::Row(Box::new(copy)), Entry::Separator, Entry::Row(Box::new(go))]
    };
    // Each entry, as whether it's a row that copies, or none where it's a line.
    let copying = |entries: Vec<Entry>| -> Vec<Option<bool>> {
        let copies = |entry: &Entry| match entry {
            Entry::Row(row) => Some(row.does == Does::Copies),
            Entry::Separator | Entry::Label(_) => None,
        };
        entries.iter().map(copies).collect()
    };

    assert_eq!(copying(in_order(link(), Input::Touch)), [Some(true), Some(false), None, Some(false)]);
    assert_eq!(copying(in_order(link(), Input::Pointer)), [Some(false), Some(true), None, Some(false)]);
}

#[gpui_kit::test]
fn a_copy_button_shown_under_the_pointer_isnt_drawn_under_touch(cx: &mut gpui_kit::TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let cx = cx.add_empty_window();

    let shown = |input| {
        move |window: &mut Window, cx: &mut App| {
            Combination { reach: Reach::Desk, input }.give_to(window);
            crate::copy_button_shown_while_over("row", "copy", "it", "Copy", window, cx).is_some()
        }
    };
    assert!(cx.update(shown(Input::Pointer)), "With a pointer, the button shows under it");
    assert!(!cx.update(shown(Input::Touch)), "Under touch, nothing rests on it, so there's no button");
}

actions!(menus_tests, [Archive]);

type Shown = Rc<RefCell<Vec<bool>>>;

fn archiving(shown: &Shown) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static {
    let shown = shown.clone();
    move |menu, _, _| {
        let menu = menu.row(menu_row("Archive").key(Box::new(Archive)));
        let rows = menu.entries.iter().filter_map(|entry| match entry {
            Entry::Row(row) => Some(row.key.is_some()),
            Entry::Separator | Entry::Label(_) => None,
        });
        shown.borrow_mut().extend(rows);
        menu
    }
}

struct Archivable(Shown);

impl Render for Archivable {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(div().size(px(100.0)).right_click_menu(archiving(&self.0), window))
    }
}

#[gpui_kit::test]
fn a_right_click_menus_rows_show_no_keys_and_a_buttons_show_them_with_a_pointer(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let shown = Shown::default();
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        Archivable(shown.clone())
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let press = point(px(10.0), px(10.0));

    cx.simulate_mouse_down(press, MouseButton::Right, gpui_kit::Modifiers::default());
    cx.simulate_mouse_up(press, MouseButton::Right, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    let from_a_button =
        |window: &mut Window, cx: &mut App| drop(PopupMenu::build(window, cx, menu(archiving(&shown), window)));
    cx.update(from_a_button);
    cx.update(|window, _| Combination { reach: Reach::Desk, input: Input::Touch }.give_to(window));
    cx.update(from_a_button);

    assert_eq!(*shown.borrow(), [false, true, false], "right-clicked, from a button, and from a button under touch");
}

/// What each menu was built for, in the order they opened.
type BuiltFor = Rc<RefCell<Vec<Combination>>>;

fn noting(built_for: &BuiltFor) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static {
    let built_for = built_for.clone();
    move |menu, _, _| {
        built_for.borrow_mut().push(menu.opened_from);
        menu.row(menu_row("Archive"))
    }
}

/// A computer's window with a square that opens a menu on a right click and a button that opens one, and the same in
/// a part drawn for a phone.
struct WhatOpensMenus(BuiltFor);

impl Render for WhatOpensMenus {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let built_for = self.0.clone();
        let both = move |part: &str, window: &Window| {
            let id = |what: &str| ElementId::Name(format!("{part}: {what}").into());
            let square = div().id(id("square")).test_support().size(px(50.0));
            let button = crate::button(id("button"), ButtonKind::Outlined, ControlSize::Regular, "Open");
            div()
                .child(square.right_click_menu(noting(&built_for), window))
                .child(button.menu(Anchor::TopLeft, noting(&built_for)))
        };
        let phones = both.clone();
        div()
            .flex()
            .gap(px(100.0))
            .child(both("the window's", window))
            .child(Combination::PHONE.around(move |window, _| phones("a phone's", window)))
    }
}

#[gpui_kit::test]
fn a_menu_is_built_for_where_what_opens_it_is_drawn(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let built_for = BuiltFor::default();
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        WhatOpensMenus(built_for.clone())
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    for part in ["the window's", "a phone's"] {
        for (what, button) in [("square", MouseButton::Right), ("button", MouseButton::Left)] {
            let id = ElementId::Name(format!("{part}: {what}").into());
            let center = cx.update(|window, _| window.find(id).bounds().center());
            cx.simulate_mouse_down(center, button, Modifiers::default());
            cx.simulate_mouse_up(center, button, Modifiers::default());
            cx.run_until_parked();
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
    }

    let (computer, phone) = (Combination::COMPUTER, Combination::PHONE);
    assert_eq!(*built_for.borrow(), [computer, computer, phone, phone], "right-clicked, then from a button");
}
