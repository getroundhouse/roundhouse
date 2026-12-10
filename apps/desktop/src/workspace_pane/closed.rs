use std::cmp::Reverse;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::{
    Anchor, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels, SharedString, Styled, Window, div, px,
};
use look::{Hand as _, IconSizing as _, Sizing as _};
use protocol::model::SessionId;

use super::WorkspacePane;

/// Room for a title of a few words beside how long ago, so a long one is cut short rather than widening the menu.
const MENU_WIDTH: Pixels = px(320.0);
/// The button's group, so its icon lights up wherever the pointer is over the button, not only over the icon.
const BUTTON_GROUP: &str = "closed-chats";

/// Keeps the button lit while it's open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    Shut,
    Open,
}

struct ClosedChat {
    id: SessionId,
    title: SharedString,
    closed_at_ms: i64,
}

impl WorkspacePane {
    /// The menu is made each time it opens, so how long ago is as of then.
    pub(super) fn closed_chats(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let mut closed: Vec<ClosedChat> = self
            .sessions()
            .iter()
            .filter_map(|session| {
                let closed_at_ms = session.closed_at_ms?;
                Some(ClosedChat { id: session.id.clone(), title: session.label().to_string().into(), closed_at_ms })
            })
            .collect();
        if closed.is_empty() {
            return None;
        }
        closed.sort_by_key(|chat| Reverse(chat.closed_at_ms));
        let colors = look::colors(cx);
        let (lit, muted) = (colors.text, colors.text_muted);
        let resting = match self.closed_menu {
            Menu::Open => lit,
            Menu::Shut => muted,
        };
        let icon = div()
            .text_color(resting)
            .group_hover(BUTTON_GROUP, move |s| s.text_color(lit))
            .child(Icon::new(IconName::RotateCcwClock).sized(look::ControlSize::Regular.icon(), window));
        let (this, on_open) = (cx.weak_entity(), cx.weak_entity());
        let button = Button::new("closed-chats")
            .hand()
            .custom(ButtonCustomVariant::new(cx))
            .sized_square(look::ControlSize::Regular, window)
            .child(icon)
            .accessibility_label("Closed chats")
            .tooltip("Closed chats")
            .dropdown_menu_with_anchor(
                Anchor::TopRight,
                look::menu(move |mut menu, _, cx| {
                    let now_ms = look::now_ms(cx);
                    menu = menu.width(MENU_WIDTH);
                    for chat in &closed {
                        let (this, id) = (this.clone(), chat.id.clone());
                        let row = row(chat.title.clone(), look::ago(chat.closed_at_ms, now_ms));
                        menu = menu.row(row.on_choose(move |_, cx| {
                            let _ = this.update(cx, |t, cx| t.reopen_chat(id.clone(), cx));
                        }));
                    }
                    menu
                }),
            )
            .on_open_change(move |open, _, cx| {
                let menu = if *open { Menu::Open } else { Menu::Shut };
                let _ = on_open.update(cx, |t, cx| {
                    t.closed_menu = menu;
                    cx.notify();
                });
            });
        Some(div().group(BUTTON_GROUP).child(button))
    }
}

/// No icon, since every row reopens its chat, and no mark, because a mark says what a chat's agent is doing, and
/// closing a chat stops its agent.
fn row(title: SharedString, ago: String) -> look::MenuRow {
    look::menu_row(title).note(ago, look::NoteKind::Detail)
}
