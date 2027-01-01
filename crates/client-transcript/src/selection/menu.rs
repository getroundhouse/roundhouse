//! What a right-click offers on the words of a chat, a document or a proposal's page. What's drawn among them, such as
//! a chip or an image, has a menu of its own.

use client_ui::{copy_reply_row, copy_selected_row, roundhouse_link_rows, web_link_rows};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    Styled as _, Window, div,
};
use look::{Input, Menu, RightClickMenu as _};
use protocol::link::Link;

use super::Selection;
use super::places::text_under;

impl Selection {
    /// `view` is what the texts' focus is on, so Shift-F10 opens the menu too.
    ///
    /// *Not built:* a menu under touch, where a long press would lift the whole chat.
    pub(crate) fn with_menu(&self, view: Div, window: &Window) -> AnyElement {
        if Input::of(window) == Input::Touch {
            return view.into_any_element();
        }
        let of = self.clone();
        view.right_click_menu(move |menu, window, cx| of.rows(menu, None, window, cx), window).into_any_element()
    }

    /// For a reply, which can be copied whole as the agent wrote it, which is `text`.
    pub(crate) fn with_reply_menu(&self, id: ElementId, reply: AnyElement, text: &str, window: &Window) -> AnyElement {
        if Input::of(window) == Input::Touch {
            return reply;
        }
        let (of, text) = (self.clone(), SharedString::from(text.to_owned()));
        div()
            .id(id)
            .w_full()
            .child(reply)
            .right_click_menu(move |menu, window, cx| of.rows(menu, Some(&text), window, cx), window)
            .into_any_element()
    }

    /// Nothing away from the words, unless the keyboard asked, which has no place of its own.
    fn rows(&self, menu: Menu, reply: Option<&SharedString>, window: &mut Window, cx: &mut App) -> Menu {
        let pointing = !window.last_input_was_keyboard();
        if pointing && reply.is_none() && !self.is_under(window) {
            return menu;
        }
        let link = if pointing { self.link_under(window) } else { None };
        let linked = link.is_some();
        let menu = match link {
            Some(url) => self.link_rows(&url, menu, window, cx).separator(),
            None => menu,
        };
        if self.ordered().is_some() {
            let of = self.clone();
            return menu.row(copy_selected_row().on_choose(move |_, cx| of.copy(cx)));
        }
        match reply {
            Some(text) if !linked => menu.row(copy_reply_row(text.to_string())),
            Some(_) | None => menu,
        }
    }

    /// Find's bar, say, can lie over the words.
    fn is_under(&self, window: &Window) -> bool {
        let selecting = self.inner.borrow();
        selecting.surface.as_ref().is_some_and(|surface| surface.is_hovered(window))
            && text_under(&selecting.drawn, window.mouse_position()).is_some()
    }

    fn link_under(&self, window: &Window) -> Option<SharedString> {
        let at = window.mouse_position();
        let selecting = self.inner.borrow();
        let text = text_under(&selecting.drawn, at)?;
        let (leaf, geometry) = text.showing().find(|(_, geometry)| geometry.bounds().contains(&at))?;
        self.texts.link(&text.text, *leaf, |words| geometry.draws(words, at, text.bounds))
    }

    fn link_rows(&self, url: &str, menu: Menu, window: &mut Window, cx: &mut App) -> Menu {
        if Link::uses_scheme(url) {
            let (Some(open), Ok(link)) = (self.roundhouse.clone(), url.parse::<Link>()) else { return menu };
            let opened = link.clone();
            return roundhouse_link_rows(menu, &link, move |cx| open(&opened, cx), window);
        }
        match &self.file_links {
            Some(files) => files.rows_of(url, menu, window, cx),
            None => web_link_rows(menu, url),
        }
    }
}
