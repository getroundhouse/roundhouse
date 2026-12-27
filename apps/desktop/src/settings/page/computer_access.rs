//! Settings' Computer access page. It lists this computer's own hub too, since running it here gives its chats no
//! access to this computer.

use client_ui::computer_access::{self as page, AllowedHub, ComputerAccess, allowed_hub};
use gpui_kit::{App, IntoElement as _, ParentElement as _, RenderOnce, Window};
use protocol::model::HubKey;

use super::{Body, Page, PageId, layout};
use crate::computer_access;
use crate::names::THIS_MACHINE;

pub(super) fn page() -> Page {
    Page {
        id: PageId::ComputerAccess,
        name: page::TITLE.into(),
        icon: page::ICON,
        body: Body::Own {
            about: "Allow requests from hubs. Approve remote commands to run on this computer.",
            draw: Box::new(|_| Access.into_any_element()),
        },
    }
}

#[derive(gpui_kit::IntoElement)]
struct Access;

impl RenderOnce for Access {
    fn render(self, window: &mut Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        let settings = crate::settings::get(cx);
        let allowed = &settings.computer_access;
        let local = row(None, format!("{THIS_MACHINE}’s hub"), allowed).here();
        let saved = settings.hubs.into_iter().map(|hub| row(Some(hub.hub_key), hub.hub_name, allowed)).collect();
        let computer = computer_access::this_computers_name(cx);
        let shown = ComputerAccess { computer, local, saved };
        layout::page(layout::FORM).child(shown.draw(window, cx))
    }
}

fn row(hub: Option<HubKey>, name: String, allowed: &computer_access::AllowedHubs) -> AllowedHub {
    let id = hub.as_ref().map_or_else(|| "allow-this-hub".to_owned(), |hub| format!("allow-{hub}"));
    let on = allowed.access(hub.as_ref()).is_some();
    allowed_hub(id, name, on).on_flip(move |on, window, cx| computer_access::allow(hub.as_ref(), *on, window, cx))
}
