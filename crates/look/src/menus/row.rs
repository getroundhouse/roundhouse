use std::rc::Rc;

use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, App, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};

use super::NoteKind;
use crate::colors::colors;
use crate::dimensions::Reach;
use crate::space::Space;
use crate::tooltips::Tooltipped as _;
use crate::typography::{Type, Typeset};

type Choose = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

pub fn menu_row(words: impl Into<SharedString>) -> MenuRow {
    MenuRow {
        words: words.into(),
        icon: None,
        key: None,
        note: None,
        chosen: false,
        off: false,
        does: Does::Else,
        tooltip: None,
        choose: None,
    }
}

/// Where that changes how it's drawn or where it goes in its menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Does {
    Removes,
    Copies,
    Else,
}

#[must_use]
pub struct MenuRow {
    words: SharedString,
    icon: Option<Icon>,
    pub(super) key: Option<Box<dyn Action>>,
    note: Option<(SharedString, NoteKind)>,
    chosen: bool,
    off: bool,
    pub(super) does: Does,
    tooltip: Option<SharedString>,
    choose: Option<Choose>,
}

impl MenuRow {
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Shows the key `action` is bound to, and dispatches `action` when the row is chosen, unless `on_choose` gave it
    /// something else to do.
    pub fn key(mut self, action: Box<dyn Action>) -> Self {
        self.key = Some(action);
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>, kind: NoteKind) -> Self {
        self.note = Some((note.into(), kind));
        self
    }

    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// On a handheld it's in the error's colour and comes last, as an iPhone's own menus draw one, and whoever fills
    /// the menu asks first, in an action sheet.
    pub fn removes(mut self) -> Self {
        self.does = Does::Removes;
        self
    }

    /// Under touch it comes first in its menu, and with a pointer it stays where it's put.
    pub fn copies(mut self) -> Self {
        self.does = Does::Copies;
        self
    }

    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// Assistive apps are told it too, as its description, since they don't read a tooltip out.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn on_choose(mut self, choose: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.choose = Some(Rc::new(choose));
        self
    }

    pub(super) fn without_key(self) -> Self {
        MenuRow { key: None, ..self }
    }

    /// The kit's item for it, which the kit draws all of, or one drawn here where it has a note or a tooltip. `reach`
    /// is the one where what opened the menu is drawn.
    pub(super) fn kit(self, reach: Reach) -> PopupMenuItem {
        let MenuRow { words, icon, key, note, chosen, off, does, tooltip, choose } = self;
        let item = if note.is_some() || tooltip.is_some() {
            let hint = key.as_ref().map(|k| k.boxed_clone());
            PopupMenuItem::element(move |window, cx| {
                drawn(&words, note.as_ref(), tooltip.as_ref(), hint.as_deref(), window, cx)
            })
        } else {
            PopupMenuItem::new(words)
        };
        item.when_some(icon, PopupMenuItem::icon)
            .when_some(key, PopupMenuItem::action)
            .checked(chosen)
            .when(does == Does::Removes && reach == Reach::Handheld, PopupMenuItem::danger)
            .disabled(off)
            .when_some(choose, |item, choose| item.on_click(move |_, window, cx| choose(window, cx)))
    }
}

fn drawn(
    words: &SharedString,
    note: Option<&(SharedString, NoteKind)>,
    tooltip: Option<&SharedString>,
    action: Option<&dyn Action>,
    window: &Window,
    cx: &App,
) -> gpui_kit::AnyElement {
    let colors = colors(cx);
    let label = match note {
        Some((note, _)) => SharedString::from(format!("{words}, {note}")),
        None => words.clone(),
    };
    h_flex()
        .id(words.clone())
        .flex_1()
        .min_w_0()
        .gap(Space::Small)
        .aria_label(label)
        .when_some(tooltip.cloned(), |row, tooltip| {
            let described = tooltip.clone();
            row.aria_description(described).says(tooltip, window)
        })
        .child(div().flex_1().min_w_0().truncate().child(words.clone()))
        .when_some(note.cloned(), |row, (note, kind)| {
            row.child(
                div()
                    .flex_none()
                    .typeset(Type::Detail, window)
                    .when(kind == NoteKind::Count, Typeset::emphasis)
                    .text_color(kind.color(colors))
                    .child(note),
            )
        })
        // The kit draws the key on a standard row. On a row with a note we draw the entire label ourselves.
        .children(action.and_then(|action| crate::keys::menu_key(action, window)))
        // So a test finds it by what it tells assistive apps, as it does a row the kit draws.
        .test_support()
        .into_any_element()
}

impl gpui_kit::prelude::FluentBuilder for MenuRow {}
