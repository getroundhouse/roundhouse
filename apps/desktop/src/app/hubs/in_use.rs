//! Whether someone could be working in the app on a hub, which each hub it has shown hears, so a hub that updates
//! itself waits until nobody is. Only the hub on screen can be, and none is while the app is away in the menu bar or
//! the tray, or once nobody has used this computer for [`IDLE_AFTER`], whatever shows on it.

use std::time::Duration;

use gpui_kit::{App, Context};

use super::host::Hubs;
use crate::machine::Machine;

/// Long enough for someone reading, or away for a coffee, to still be working in it. *Unconfirmed.*
const IDLE_AFTER: Duration = Duration::from_mins(30);
/// Often enough that a hub waits little longer than [`IDLE_AFTER`] once nobody is.
const LOOK_AGAIN: Duration = Duration::from_mins(1);

impl Hubs {
    /// For as long as the window is open, and at once as the app goes to the menu bar or the tray, or comes back. Each
    /// look tells every hub, which is said again only once it changes, so a hub selected since hears it too.
    pub(super) fn keep_saying_in_use(cx: &mut Context<Self>) {
        crate::menu_bar::observe(cx, |host, cx| host.say_in_use(cx)).detach();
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
        for (key, view) in &self.views {
            view.read(cx).hub().set_in_use(in_use && *key == self.selected);
        }
    }
}

pub(crate) fn in_use(cx: &App) -> bool {
    !crate::menu_bar::away(cx) && (Machine::of(cx).since_input)().is_none_or(|since| since < IDLE_AFTER)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::TestAppContext;

    use crate::last_input::last_input_was;

    fn in_use_with_last_input(ago: Option<Duration>, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| {
            last_input_was(ago, cx);
            super::in_use(cx)
        })
    }

    #[gpui_kit::test]
    fn the_app_is_in_use_until_nobody_has_used_the_computer_for_half_an_hour(cx: &mut TestAppContext) {
        let (just_under, half_an_hour) = (Duration::from_secs(29 * 60 + 59), Duration::from_mins(30));

        assert!(in_use_with_last_input(Some(just_under), cx));
        assert!(!in_use_with_last_input(Some(half_an_hour), cx));
        assert!(in_use_with_last_input(None, cx), "as on Linux, which can't tell when it was last used");
    }
}
