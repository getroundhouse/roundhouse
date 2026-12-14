//! Whether someone could be working in the app, which each hub hears, so a hub that updates itself waits until nobody
//! is. Nobody is while the app is away in the menu bar or the tray, or once nobody has used this computer for
//! [`IDLE_AFTER`], whatever shows on it.

use std::time::Duration;

use gpui_kit::{App, Context};

use super::host::{Hubs, open_hubs};
use crate::machine::Machine;

/// Long enough for someone reading, or away for a coffee, to still be working in it. *Unconfirmed.*
const IDLE_AFTER: Duration = Duration::from_mins(30);
/// Often enough that a hub waits little longer than [`IDLE_AFTER`] once nobody is.
const LOOK_AGAIN: Duration = Duration::from_mins(1);

impl Hubs {
    /// For as long as the window is open. Each look tells every hub, which is said again only once it changes, so a
    /// hub selected since hears it too.
    pub(super) fn keep_saying_in_use(cx: &mut Context<Self>) {
        cx.spawn(async move |host, cx| {
            loop {
                if host.update(cx, |host, cx| host.say_in_use(cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
        })
        .detach();
    }

    pub(super) fn say_in_use(&self, cx: &App) {
        let in_use = in_use(cx);
        for view in self.views.values() {
            view.read(cx).hub().set_in_use(in_use);
        }
    }
}

/// At once, rather than at the next look, as the app goes to the menu bar or the tray, or comes back.
pub(crate) fn say_in_use(cx: &App) {
    if let Some(host) = open_hubs(cx) {
        host.read(cx).say_in_use(cx);
    }
}

fn in_use(cx: &App) -> bool {
    !crate::menu_bar::away(cx) && (Machine::of(cx).since_input)().is_none_or(|since| since < IDLE_AFTER)
}
