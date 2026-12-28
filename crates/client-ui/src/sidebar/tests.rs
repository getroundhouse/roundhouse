use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Bounds, Context, Focusable as _, InteractiveElement as _, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Pixels, Render, Styled as _, TestAppContext, VisualTestContext, Window, point, px,
};
use look::{Combination, motion};
use protocol::model::ProjectId;

use super::{ProjectPicker, add_menu, clear_filter, filter_projects, sliders, toolbar, workspace_plus};

struct Controls {
    presses: usize,
    width: Pixels,
}

impl Render for Controls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plus = workspace_plus("plus".into(), self.width, window, cx).button(|button| {
            button.shown_while_over("group").keeps_its_press().on_click(cx.listener(|view, _, _, _| view.presses += 1))
        });
        let filter = clear_filter("A project with a very long name");
        v_flex().w(self.width).child(h_flex().group("group").w_full().justify_end().child(plus)).child(toolbar(
            sliders(),
            filter_projects(),
            Some(filter),
            add_menu(),
            window,
        ))
    }
}

fn open(cx: &mut TestAppContext, width: Pixels, reduced: bool) -> (gpui_kit::Entity<Controls>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        look::apply(Combination::COMPUTER, cx);
        cx.set_reduce_motion(reduced);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        Controls { presses: 0, width }
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (view, cx)
}

fn plus(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let plus = window.find("plus");
        assert_eq!(plus.label(), Some("New workspace"));
        plus.bounds()
    })
}

#[gpui_kit::test]
fn the_plus_grows_left_and_stays_open_through_a_press_on_the_words(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, px(289.0), false);
    let rest = plus(cx);
    assert_eq!(rest.size.width, rest.size.height);

    cx.simulate_mouse_move(rest.center(), None, Modifiers::default());
    plus(cx);
    cx.executor().advance_clock(motion::FADE / 2);
    assert!(cx.update(Window::simulate_next_frame) > 0);
    let midway = plus(cx);
    cx.executor().advance_clock(motion::FADE / 2);
    cx.update(Window::simulate_next_frame);
    let full = plus(cx);
    assert!(rest.left() > midway.left() && midway.left() > full.left());
    assert_eq!([midway.right(), full.right()], [rest.right(); 2]);
    assert_eq!(cx.update(Window::simulate_next_frame), 0);

    let words = full.center();
    assert!(words.x < rest.left());
    cx.simulate_mouse_down(words, MouseButton::Left, Modifiers::default());
    let moved = words + point(px(1.0), px(0.0));
    cx.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::default());
    plus(cx);
    cx.executor().advance_clock(motion::FADE);
    assert_eq!(plus(cx), full);
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::default());
    assert_eq!(view.read_with(cx, |view, _| view.presses), 1);

    cx.simulate_mouse_move(point(px(0.0), px(0.0)), None, Modifiers::default());
    plus(cx);
    cx.executor().advance_clock(motion::FADE);
    cx.update(Window::simulate_next_frame);
    assert_eq!(plus(cx), rest);
    assert_eq!(cx.update(Window::simulate_next_frame), 0);
}

#[gpui_kit::test]
fn keyboard_focus_reveals_the_plus_immediately_under_reduce_motion(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, px(220.0), true);
    let rest = plus(cx);

    cx.simulate_keystrokes("a");
    cx.update(Window::focus_next);
    let revealed = plus(cx);
    assert_eq!(rest.right(), revealed.right());
    assert!(rest.left() > revealed.left());
    cx.update(Window::focus_next);
    assert_eq!(plus(cx), rest);
    assert_eq!(cx.update(Window::simulate_next_frame), 0);

    cx.update(|window, _| {
        let sliders = window.find("sort-workspaces");
        assert_eq!(sliders.label(), Some("Arrange workspaces"));
        let filter = window.find("clear-project-filter").bounds();
        let add = window.find("sidebar-add").bounds();
        let funnel = window.find("filter-projects").bounds();
        assert!(sliders.bounds().right() <= funnel.left() && funnel.right() <= filter.left());
        assert!(filter.right() <= add.left());
        assert!(filter.size.width > px(0.0));
        assert!(add.right() <= px(220.0));
    });
}

#[gpui_kit::test]
fn the_filter_applies_only_a_chosen_result_and_clearing_a_search_keeps_the_selection(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(Combination::COMPUTER, cx));
    let choices = Rc::new(RefCell::new(Vec::new()));
    let log = choices.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        Combination::give_the_apps_to(window, cx);
        let projects = ["guide", "atlas", "atlas-docs"].map(|name| (ProjectId::from(name), name.to_owned()));
        let picker = ProjectPicker::new(projects, Some(ProjectId::from("guide")), window, cx, move |id, _, _| {
            log.borrow_mut().push(id);
        });
        picker.focus_handle(cx).focus(window, cx);
        picker
    });
    cx.run_until_parked();
    cx.simulate_input("ATL");
    cx.run_until_parked();
    cx.update(|w, cx| w.press("down", cx));
    cx.run_until_parked();
    assert!(choices.borrow().is_empty());
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    assert_eq!(choices.borrow_mut().pop(), Some(Some(ProjectId::from("atlas-docs"))));
    cx.simulate_input("x");
    cx.run_until_parked();
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    assert!(choices.borrow().is_empty());
    cx.update(|w, cx| w.click("clear-query", cx));
    cx.run_until_parked();
    assert!(choices.borrow().is_empty());
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    assert_eq!(choices.borrow_mut().pop(), Some(Some(ProjectId::from("guide"))));
    cx.update(|w, cx| w.click(("project-filter-row", 0usize), cx));
    cx.run_until_parked();
    assert_eq!(choices.borrow_mut().pop(), Some(None));
}

#[gpui_kit::test]
fn arrow_keys_scroll_the_results_without_moving_the_search_field(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(Combination::COMPUTER, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        let projects = (1..=12).map(|i| {
            let name = format!("map-{i}");
            (ProjectId::from(name.as_str()), name)
        });
        let picker = ProjectPicker::new(projects, None, window, cx, |_, _, _| {});
        picker.focus_handle(cx).focus(window, cx);
        picker
    });
    cx.run_until_parked();
    let search = cx.update(|w, _| w.find("find-project").bounds());
    for (key, index) in [("down", 12usize), ("up", 0usize)] {
        cx.update(|w, _| assert!(!w.find(("project-filter-row", index)).visible()));
        for _ in 0..12 {
            cx.update(|w, cx| w.press(key, cx));
            cx.run_until_parked();
        }
        cx.update(|w, _| {
            assert!(w.find(("project-filter-row", index)).visible());
            assert_eq!(w.find("find-project").bounds(), search);
        });
    }
}

#[derive(Default)]
struct Archive {
    switches: usize,
    opened: usize,
    dismissed: usize,
    retried: usize,
}

impl Render for Archive {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let warning = super::archive_warning("see-warning", "alder", window, cx)
            .on_click(cx.listener(|view, _, _, _| view.opened += 1));
        let workspace = super::WorkspaceRow {
            id: "alder".into(),
            name: "alder".into(),
            project: None,
            mark: (look::Signal::Idle, look::Work::NoPr),
            needs_a_look: false,
            selected: false,
            end: Some(warning.into_any_element()),
        };
        let row = workspace
            .draw(&look::LineText::new(window, cx), cx)
            .on_click(cx.listener(|view, _, _, _| view.switches += 1));
        let details = super::archive_details("Folder in use", "Close any apps using alder’s folder, then try again.")
            .on_dismiss(cx.listener(|view, _, _, _| view.dismissed += 1))
            .on_retry(cx.listener(|view, _, _, _| view.retried += 1));
        v_flex().w(px(289.0)).child(row).child(details)
    }
}

#[gpui_kit::test]
fn the_archive_warning_leaves_the_workspace_alone_and_dismiss_never_retries(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        Archive::default()
    });
    for (id, expected) in
        [("see-warning", [0, 1, 0, 0]), ("dismiss", [0, 1, 1, 0]), ("retry", [0, 1, 1, 1]), ("alder", [1, 1, 1, 1])]
    {
        let target = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.find(id).bounds().center()
        });
        cx.simulate_click(target, Modifiers::default());
        let calls = view.read_with(cx, |v, _| [v.switches, v.opened, v.dismissed, v.retried]);
        assert_eq!(calls, expected, "{id}");
    }
}
