use gpui_kit::component::menu::{ContextMenu, ContextMenuExt, PopupMenu};
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, DismissEvent, FocusHandle, Focusable as _, IntoElement, ParentElement,
    Pixels, SharedString, Styled, Task, WeakEntity, Window,
};

use super::row::Does;
use super::{MenuRow, menu_row};
use crate::{Combination, Input};

/// Built each time it opens, for the combination where what opens it is drawn, since a right-click menu is built as a
/// handler runs, which finds only the window's combination.
#[must_use]
pub struct Menu {
    kit: PopupMenu,
    open: WeakEntity<PopupMenu>,
    keys: Keys,
    pub(super) opened_from: Combination,
    pub(super) entries: Vec<Entry>,
}

/// Every menu's do but a right-click menu's, which is itself a shortcut, and only with a pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    Shown,
    Hidden,
}

pub(super) enum Entry {
    Row(Box<MenuRow>),
    Separator,
    Label(SharedString),
}

impl Menu {
    pub fn open(&self) -> OpenMenu {
        OpenMenu(self.open.clone())
    }

    /// A menu opened by its host, such as when a button needs a choice after it has tried its action.
    pub fn in_popover(
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<gpui_kit::base::PopoverState>,
        build: impl Fn(Self, &mut Window, &mut App) -> Self + 'static,
    ) -> gpui_kit::AnyView {
        let state = cx.weak_entity();
        window
            .use_keyed_state(key, cx, |window, cx| {
                let popup = PopupMenu::build(window, cx, menu(build, window));
                window
                    .subscribe(&popup, cx, move |_, _: &DismissEvent, window, cx| {
                        let _ = state.update(cx, |state, cx| state.dismiss(window, cx));
                    })
                    .detach();
                popup.focus_handle(cx).focus(window, cx);
                popup
            })
            .read(cx)
            .clone()
            .into()
    }

    /// Fill this menu once the choices arrive. Closing it or opening a new one leaves the old reply nowhere to go.
    pub fn loading<T: 'static>(
        mut self,
        waiting: &'static str,
        reading: Task<T>,
        window: &Window,
        cx: &mut App,
        fill: impl FnOnce(Self, T, &mut App) -> Self + 'static,
    ) -> Self {
        let window = window.window_handle();
        let (open, keys, opened_from) = (self.open.clone(), self.keys, self.opened_from);
        let entries = std::mem::take(&mut self.entries);
        cx.spawn(async move |cx| {
            let reply = reading.await;
            let _ = window.update(cx, |_, window, cx| {
                let _ = open.update(cx, |popup, cx| {
                    popup.rebuild(window, cx, |kit, _, cx| {
                        let menu = Self { kit, open: cx.weak_entity(), keys, opened_from, entries };
                        fill(menu, reply, cx).kit()
                    });
                });
            });
        })
        .detach();
        self.label(waiting)
    }

    pub fn row(mut self, row: MenuRow) -> Self {
        let row =
            if self.keys == Keys::Hidden || self.opened_from.input == Input::Touch { row.without_key() } else { row };
        self.entries.push(Entry::Row(Box::new(row)));
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    pub fn label(mut self, words: impl Into<SharedString>) -> Self {
        self.entries.push(Entry::Label(words.into()));
        self
    }

    /// Shows its rows' keys, and sends their actions, from `focus` rather than from the menu, such as from the field a
    /// menu beside it is for.
    pub fn keys_from(mut self, focus: FocusHandle) -> Self {
        self.kit = self.kit.action_context(focus);
        self
    }

    /// Makes it scroll once its rows would make it taller than half the window, or 450px, and open on the row that's
    /// chosen.
    pub fn scrolls(mut self) -> Self {
        self.kit = self.kit.scrollable(true);
        self
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.kit = self.kit.min_w(width).max_w(width);
        self
    }
}

/// Builds a menu with `build`, for something that opens it but isn't one of `look`'s, such as the kit's own button.
/// `window` is the one what opens it is being drawn in.
pub fn menu(
    build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
    window: &Window,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    built(build, Keys::Shown, window)
}

fn built(
    build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
    keys: Keys,
    window: &Window,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    let opened_from = Combination::of(window);
    move |kit, window, cx| {
        let open = cx.entity().downgrade();
        build(Menu { kit, open, keys, opened_from, entries: Vec::new() }, window, cx).kit()
    }
}

impl Menu {
    /// Under touch, the rows that copy come first, since a long press opens Copy first on anything, as a message's does
    /// in Messages.
    fn kit(self) -> PopupMenu {
        let Menu { kit, opened_from, entries, .. } = self;
        // The check marks the current value. Only the pointer or a key highlights a row.
        let kit = kit.highlight_checked_on_open(false);
        in_order(entries, opened_from.input).into_iter().fold(kit, |kit, entry| match entry {
            Entry::Row(row) => kit.item(row.kit(opened_from.reach)),
            Entry::Separator => kit.separator(),
            Entry::Label(words) => kit.label(words),
        })
    }
}

pub(super) fn in_order(entries: Vec<Entry>, input: Input) -> Vec<Entry> {
    match input {
        Input::Pointer => entries,
        Input::Touch => {
            let copies = |entry: &Entry| matches!(entry, Entry::Row(row) if row.does == Does::Copies);
            let (first, rest): (Vec<_>, Vec<_>) = entries.into_iter().partition(copies);
            first.into_iter().chain(rest).collect()
        }
    }
}

#[derive(Clone)]
pub struct OpenMenu(WeakEntity<PopupMenu>);

impl OpenMenu {
    pub(crate) fn kit(&self) -> Option<gpui_kit::Entity<PopupMenu>> {
        self.0.upgrade()
    }

    /// It closes once nothing holds it.
    pub fn is_open(&self) -> bool {
        self.0.upgrade().is_some()
    }

    pub fn is(&self, other: &OpenMenu) -> bool {
        self.0.entity_id() == other.0.entity_id()
    }

    /// Whether it's dismissed or goes without that, as when what opened it is no longer drawn.
    pub fn on_close<V: 'static>(&self, cx: &mut Context<V>, closed: impl Fn(&mut V, &mut Context<V>) + 'static) {
        let Some(menu) = self.0.upgrade() else { return };
        let closed = std::rc::Rc::new(closed);
        let dismissed = closed.clone();
        cx.subscribe(&menu, move |view, _, _: &DismissEvent, cx| dismissed(view, cx)).detach();
        cx.observe_release(&menu, move |view, _, cx| closed(view, cx)).detach();
    }
}

pub trait RightClickMenu: ContextMenuExt + Sized {
    /// Its rows show no keys, since the menu is itself a shortcut. `window` is the one it's being drawn in.
    #[track_caller]
    fn right_click_menu(
        self,
        build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
        window: &Window,
    ) -> ContextMenu<Self> {
        self.context_menu(built(build, Keys::Hidden, window))
    }

    /// Under touch, a long press on it opens a menu that copies `text`, as a copy button shown under the pointer would,
    /// since nothing rests on it there. A menu takes its trigger's element ID, so this needs one.
    fn copied_by_a_long_press(self, text: impl Into<SharedString>, window: &Window) -> AnyElement
    where
        Self: ParentElement + Styled + IntoElement + 'static,
    {
        if Input::of(window) == Input::Pointer {
            return self.into_any_element();
        }
        let text = text.into();
        self.right_click_menu(move |menu, _, _| menu.row(copy_row(text.clone())), window).into_any_element()
    }
}

fn copy_row(text: SharedString) -> MenuRow {
    menu_row("Copy")
        .icon(gpui_kit::assets::IconName::Copy)
        .copies()
        .on_choose(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())))
}

impl<T: ContextMenuExt + Sized> RightClickMenu for T {}

impl gpui_kit::prelude::FluentBuilder for Menu {}

#[cfg(any(test, feature = "testing"))]
pub fn shown_menu(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
) -> gpui_kit::AnyView {
    let build = menu(build, window);
    PopupMenu::build(window, cx, build).into()
}
