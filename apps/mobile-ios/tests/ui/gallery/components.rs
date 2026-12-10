#![cfg(test)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Bounds, Context, HeadlessAppContext, IntoElement, ParentElement as _,
    PlatformTextSystem, Render, Styled as _, Window, WindowBounds, WindowOptions, div, point, px, size,
};
use look::{ButtonKind, ControlSize, RowSize, Space, Type, Typeset as _};
use spec_screens::Picture;

const WIDTH: f32 = 402.0;

pub(super) struct Sheet {
    /// The sheet's name, which is also its image's file name in `docs/spec/screens/phone/`.
    pub(super) name: &'static str,
    /// In points.
    tall: f32,
    draws: fn(&[AnyView], &Window, &App) -> AnyElement,
    /// Made once, since a menu is a separate view.
    menus: fn(&mut Window, &mut App) -> Vec<AnyView>,
}

pub(super) const SHEETS: &[Sheet] = &[
    Sheet { name: "top-bars", tall: 440.0, draws: top_bars, menus: no_menus },
    Sheet { name: "sheet", tall: 560.0, draws: sheet, menus: no_menus },
    Sheet { name: "menus", tall: 540.0, draws: menus, menus: menus_shown },
    Sheet { name: "action-sheet", tall: 560.0, draws: action_sheet, menus: no_menus },
];

fn no_menus(_: &mut Window, _: &mut App) -> Vec<AnyView> {
    Vec::new()
}

fn tap(id: &'static str, icon: IconName) -> look::Button {
    look::icon_button(id, ButtonKind::Borderless, ControlSize::Large, icon)
}

fn said(says: &'static str, window: &Window, cx: &App) -> impl IntoElement {
    div()
        .px(Space::Medium)
        .pt(Space::Medium)
        .pb(Space::XSmall)
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child(says)
}

fn top_bars(_: &[AnyView], window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let shown = |says: &'static str, bar: look::TopBar| v_flex().child(said(says, window, cx)).child(bar);
    v_flex()
        .size_full()
        .bg(colors.pane)
        .child(shown("A title", look::top_bar("Settings")))
        .child(shown("A way back", look::top_bar("Notifications").start(tap("back-1", IconName::ChevronLeft))))
        .child(shown(
            "A line under the title, and buttons at its end",
            look::top_bar("Ada’s Mac mini")
                .under("Connected")
                .start(tap("hub", IconName::Server))
                .end(tap("new", IconName::Plus)),
        ))
        .child(shown(
            "A title that opens a choice of what the screen shows",
            look::top_bar("Show PR state in the sidebar")
                .under("sidebar-pr-state")
                .start(tap("back-2", IconName::ChevronLeft))
                .menu("chats", |menu, _, _| menu)
                .end(tap("more-1", IconName::Ellipsis)),
        ))
        .child(shown(
            "A title too long for its room",
            look::top_bar("Speed up opening a diff with thousands of changed lines")
                .under("faster-large-diffs")
                .start(tap("back-3", IconName::ChevronLeft))
                .end(tap("more-2", IconName::Ellipsis)),
        ))
        .into_any_element()
}

fn sheet(_: &[AnyView], window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let row = |id: &'static str, words: &'static str| look::list_row(id, RowSize::Regular).child(words);
    let under = v_flex()
        .size_full()
        .bg(colors.pane)
        .text_color(colors.text)
        .typeset(Type::Body, window)
        .child(look::top_bar("Git").start(tap("back", IconName::ChevronLeft)))
        .child(v_flex().px(look::ROWS_INSET).pt(Space::Small).children([
            row("under-1", "ada-l"),
            row("under-2", "roundhouse-ada"),
            row("under-3", "ada-ci"),
        ]));
    let over = look::sheet().title("Connect a GitHub account").clear(px(34.0)).child(
        v_flex()
            .px(look::ROWS_INSET)
            .py(look::ROWS_INSET)
            .child(row("sign-in", "Sign in with GitHub").opens())
            .child(row("token", "Use a token").opens())
            .child(row("app", "Create a GitHub App").opens()),
    );
    div().relative().size_full().child(under).child(over).into_any_element()
}

fn menus_shown(window: &mut Window, cx: &mut App) -> Vec<AnyView> {
    let removes = |menu: look::Menu, _: &mut Window, _: &mut App| {
        menu.row(look::menu_row("Mark as unread").icon(IconName::Mail))
            .row(look::menu_row("Rename…").icon(IconName::Pencil))
            .row(look::menu_row("Regenerate title").icon(IconName::PencilSparkles))
            .separator()
            .row(look::menu_row("Archive").icon(IconName::Archive).removes())
    };
    let chooses = |menu: look::Menu, _: &mut Window, _: &mut App| {
        menu.label("Effort")
            .row(look::menu_row("Low"))
            .row(look::menu_row("Medium"))
            .row(look::menu_row("High").chosen(true))
            .row(look::menu_row("Extra high"))
    };
    vec![look::shown_menu(window, cx, removes), look::shown_menu(window, cx, chooses)]
}

fn menus(menus: &[AnyView], window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let [removes, chooses] = menus else { unreachable!("two menus") };
    let shown = |says: &'static str, menu: &AnyView| {
        v_flex()
            .child(said(says, window, cx))
            .child(div().px(Space::Medium).w(px(MENU) + Space::Medium.size()).child(menu.clone()))
    };
    v_flex()
        .size_full()
        .bg(colors.pane)
        .text_color(colors.text)
        .child(shown("A row that removes something, last, in red", removes))
        .child(shown("Rows to choose one of, under a label, with the one chosen checked", chooses))
        .into_any_element()
}

/// A little over half the screen, as an iPhone's own menus are.
const MENU: f32 = 250.0;

fn action_sheet(_: &[AnyView], window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let row = |id: &'static str, words: &'static str| look::list_row(id, RowSize::Large).child(words);
    let under = v_flex()
        .size_full()
        .bg(colors.pane)
        .text_color(colors.text)
        .typeset(Type::Body, window)
        .child(look::top_bar("Ada’s Mac mini").under("Connected"))
        .child(v_flex().px(look::ROWS_INSET).pt(Space::Small).children([
            row("under-1", "Show PR state in the sidebar"),
            row("under-2", "Ask before deleting files"),
            row("under-3", "Read settings from TOML"),
        ]));
    let over = look::action_sheet("Archive Show PR state in the sidebar?")
        .removes("archive", "Archive", |_, _, _| {})
        .clear(px(34.0));
    div().relative().size_full().child(under).child(over).into_any_element()
}

struct Drawn {
    draws: fn(&[AnyView], &Window, &App) -> AnyElement,
    make: fn(&mut Window, &mut App) -> Vec<AnyView>,
    menus: Option<Vec<AnyView>>,
}

impl Render for Drawn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let make = self.make;
        let menus = self.menus.get_or_insert_with(|| make(window, cx));
        (self.draws)(menus, window, cx)
    }
}

pub(super) fn take(sheet: &Sheet, text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
    look::Reach::Handheld.choose();
    let mut cx = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(mobile::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        look::hold_still(client_core::fake_hub::NOW_MS, cx);
        look::apply(cx);
        look::Input::Touch.choose(cx);
    });
    let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(WIDTH), px(sheet.tall)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        focus: false,
        show: false,
        ..Default::default()
    };
    let (draws, make) = (sheet.draws, sheet.menus);
    let build = |window: &mut Window, cx: &mut App| {
        look::Reach::Handheld.give_to(window);
        cx.new(|_| Drawn { draws, make, menus: None })
    };
    let handle = cx.update(|cx| cx.open_window(options, build)).unwrap();
    let mut picture = || {
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(handle.into()).unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    let (mut last, mut same) = (picture(), 1);
    while same < 3 && Instant::now() < deadline {
        let next = picture();
        same = if next == last { same + 1 } else { 1 };
        last = next;
    }
    Picture { image: last, settled: same >= 3 }
}
