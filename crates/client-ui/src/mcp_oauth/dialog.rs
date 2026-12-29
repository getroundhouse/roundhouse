use std::borrow::Borrow;
use std::rc::Rc;

use client_core::mcp_oauth::Draft;
use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, ClickEvent, Div, Entity, InteractiveElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{BannerKind, Button, ButtonKind, ControlSize, Dialog, DialogWidth, Space};
use protocol::client::mcp_oauth::Saved;

use super::{Action, Screen};

pub(super) type Field = Entity<InputState>;
type Act = Rc<dyn Fn(Action, &mut Window, &mut App)>;

pub struct View<'a> {
    pub project: &'a str,
    pub clients: &'a [Saved],
    pub draft: Option<&'a Draft>,
    pub problem: Option<&'a str>,
    pub loading: bool,
    pub saving: bool,
    pub can_confirm: bool,
    pub act: Act,
    pub window: &'a Window,
    pub cx: &'a App,
}

pub fn problem(id: &'static str, why: String) -> look::Banner {
    look::banner(BannerKind::Error)
        .child(div().id(id).role(Role::Status).aria_label(why.clone()).child(why).test_support())
}

pub(super) fn field(label: &'static str, id: &'static str, input: &Field) -> Div {
    v_flex()
        .gap(Space::Small)
        .child(label)
        .child(look::field(id, input, look::FieldKind::Boxed, ControlSize::Regular).accessibility_label(label))
}

impl View<'_> {
    pub fn dialog(mut self, screen: &Screen<impl Borrow<Field>>) -> Dialog {
        self.can_confirm &= screen.ready(self.cx);
        let mut dialog = match (screen, self.draft) {
            (Screen::Providers, _) => self.providers(),
            (Screen::Clients(issuer), _) => self.clients(issuer),
            (Screen::Edit { client, name }, _) => self.editor(client, name.borrow()),
            (Screen::Remove(client), _) => self.removal(client),
            (Screen::Replace { client, secret }, _) => self.replace(client, secret.borrow()),
            (Screen::Custom(value), _) => self.custom(value.borrow()),
            (Screen::Settings, Some(draft)) => self.summary(draft),
            (Screen::Choose, Some(draft)) => self.choose(draft),
            (Screen::Details { name, id, secret }, Some(draft)) => {
                self.details(draft, name.borrow(), id.borrow(), secret.borrow())
            }
            (Screen::Permissions { scopes, search }, Some(draft)) => self.permissions(draft, scopes, search.borrow()),
            (Screen::Settings | Screen::Choose | Screen::Details { .. } | Screen::Permissions { .. }, None) => {
                return look::dialog("OAuth settings");
            }
        };
        if let Some(why) = self.problem {
            dialog = if matches!(screen, Screen::Settings) {
                dialog.child(crate::mcp_sign_in::explanation("oauth-problem", why.to_owned(), self.window, self.cx))
            } else {
                dialog.child(problem("oauth-problem", why.to_owned()))
            };
        }
        let act = self.act;
        dialog.width(DialogWidth::Wide).on_confirm(move |window, cx| {
            act(Action::Confirm, window, cx);
            false
        })
    }

    pub(super) fn press(&self, action: Action) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let act = self.act.clone();
        move |_, window, cx| act(action.clone(), window, cx)
    }

    pub(super) fn button(
        &self,
        id: impl Into<SharedString>,
        kind: ButtonKind,
        label: &'static str,
        action: Action,
    ) -> Button {
        look::button(id.into(), kind, ControlSize::Regular, label).off(self.saving).on_click(self.press(action))
    }

    pub(super) fn cancel(&self) -> Button {
        self.button("oauth-cancel", ButtonKind::Quiet, "Cancel", Action::Back)
    }

    pub(super) fn close(&self) -> Button {
        look::button("oauth-close", ButtonKind::Quiet, ControlSize::Regular, "Close").off(self.saving)
    }

    pub(super) fn confirm(&self, label: impl Into<SharedString>, off: bool) -> Button {
        self.confirm_kind(label, off, ButtonKind::Main)
    }

    pub(super) fn confirm_kind(&self, label: impl Into<SharedString>, off: bool, kind: ButtonKind) -> Button {
        look::button("oauth-confirm", kind, ControlSize::Regular, label).off(off || !self.can_confirm || self.saving)
    }
}
