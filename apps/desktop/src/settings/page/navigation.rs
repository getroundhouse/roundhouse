//! The selected page belongs to the hub's view. Moving up through its lists leaves that selection alone.

use gpui_kit::component::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, Entity, FocusHandle, Focusable as _, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div,
};

use super::settings_view::{Back, SettingsView};
use super::sidebar::{SECONDARY_WIDTH, grouped};
use super::{Page, PageId, Within};
use crate::app::TOP_STRIP;
use crate::window_place::MIN_WIDTH;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    All,
    Group,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub primary: Option<Pixels>,
    pub secondary: Option<Pixels>,
    pub page: Option<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    Both,
    One,
    PageOnly,
}

impl Room {
    fn for_sidebars(across: Pixels) -> Self {
        let room = across - MIN_WIDTH;
        if room >= SECONDARY_WIDTH * 2.0 {
            Self::Both
        } else if room >= SECONDARY_WIDTH {
            Self::One
        } else {
            Self::PageOnly
        }
    }

    fn layout(self, across: Pixels, preferred: Pixels, group: bool, level: Level) -> Layout {
        let room = across - MIN_WIDTH;
        if group && self == Self::Both {
            let primary = preferred.min(room - SECONDARY_WIDTH);
            return Layout {
                primary: Some(primary),
                secondary: Some(SECONDARY_WIDTH),
                page: Some(across - primary - SECONDARY_WIDTH),
            };
        }
        let (sidebar, page) = if self != Self::PageOnly {
            let width = preferred.min(room);
            (width, Some(across - width))
        } else if level == Level::Page {
            return Layout { primary: None, secondary: None, page: Some(across) };
        } else {
            (across, None)
        };
        if group && level != Level::All {
            Layout { primary: None, secondary: Some(sidebar), page }
        } else {
            Layout { primary: Some(sidebar), secondary: None, page }
        }
    }
}

#[derive(Clone)]
pub(super) struct Navigation {
    chosen: Entity<Option<PageId>>,
    level: Entity<Level>,
    focus: FocusHandle,
    group: bool,
    pub layout: Layout,
}

impl Navigation {
    pub(super) fn new(
        view: &SettingsView,
        shown: Option<&Page>,
        search: &Entity<InputState>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let across = window.viewport_size().width;
        let room = Room::for_sidebars(across);
        // When another column fits or one goes away, keep the search if typing in it. Otherwise the open
        // page takes precedence over a list the person visited earlier.
        let key = format!("settings-navigation-{}-{room:?}", view.chosen.entity_id());
        let level = window.use_keyed_state(key, cx, |window, cx| {
            if search.focus_handle(cx).is_focused(window) { Level::All } else { Level::Page }
        });
        let group = shown.is_some_and(|page| grouped(&page.id));
        let layout = room.layout(across, view.width, group, *level.read(cx));
        Self { chosen: view.chosen.clone(), level, focus: view.focus.clone(), group, layout }
    }

    pub(super) fn show_all(&self, cx: &mut App) {
        self.show(Level::All, cx);
    }

    fn show(&self, level: Level, cx: &mut App) {
        self.level.update(cx, |place, cx| {
            *place = level;
            cx.notify();
        });
    }

    pub(super) fn choose(&self, target: PageId, window: &mut Window, cx: &mut App) {
        let enter_group = self.layout.page.is_none() && self.layout.primary.is_some() && grouped(&target);
        let leaving_search = self.layout.page.is_none() || (self.layout.secondary.is_none() && grouped(&target));
        self.show(if enter_group { Level::Group } else { Level::Page }, cx);
        self.chosen.update(cx, |chosen, cx| {
            *chosen = Some(target);
            cx.notify();
        });
        if leaving_search {
            window.focus(&self.focus, cx);
        }
    }

    pub(super) fn back(&self, close: Back, window: &Window) -> impl IntoElement + use<> {
        let layout = self.layout;
        // When a list fills the window, keep Back clear of the window buttons on the right.
        let width = layout.primary.filter(|_| layout.page.is_some()).unwrap_or(SECONDARY_WIDTH);
        let (id, label, destination) = match (layout.primary, layout.secondary) {
            (Some(_), _) => ("settings-back", "Back", None),
            (None, Some(_)) => ("settings-all", "All settings", Some(Level::All)),
            (None, None) => ("settings-back", "Back", Some(if self.group { Level::Group } else { Level::All })),
        };
        let navigation = self.clone();
        let button = look::button(id, look::ButtonKind::Quiet, look::ControlSize::Regular, label)
            .icon(IconName::ArrowLeft)
            .on_click(move |event, window, cx| match destination {
                Some(level) => {
                    navigation.show(level, cx);
                    window.focus(&navigation.focus, cx);
                }
                None => close(event, window, cx),
            });
        div()
            .absolute()
            .top_0()
            .left_0()
            .w(width)
            .h(TOP_STRIP.height(window))
            .flex()
            .items_center()
            .justify_end()
            .pr(look::Space::Medium)
            .child(button)
    }
}

impl Within {
    pub(super) fn show_page(&self, page: PageId, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.chosen.update(cx, |target, cx| {
            *target = Some(page);
            cx.notify();
        });
    }
}
