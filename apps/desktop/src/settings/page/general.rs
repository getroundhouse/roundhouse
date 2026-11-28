//! General, the first page: how the app behaves wherever it is, and what its hub does whether or not the app is open.

use protocol::client::admin::HubConfigure;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use protocol::model::{HubSettings, HubSettingsChange};

use super::{Body, Control, OfHub, Page, PageId, Setting};
use crate::menu_bar;
use crate::settings::{change, get};

pub(super) fn page(hub: &OfHub) -> Page {
    let always_expand_thinking = Setting {
        name: "Always expand thinking",
        does: "Show what the agent thinks in full, rather than as a line to open.",
        control: Control::Switch {
            is_on: Box::new(|cx| Some(get(cx).always_expand_thinking)),
            set: Rc::new(|on, cx| change(cx, |settings| settings.always_expand_thinking = on)),
        },
        status_box: None,
    };
    let keep_awake = Setting {
        name: "Keep computer awake while agents are working",
        does: "The display still sleeps, and closing the lid still puts the computer to sleep.",
        control: hub_switch(
            hub,
            |settings| Some(settings.keep_awake),
            |on| HubSettingsChange { keep_awake: Some(on), ..HubSettingsChange::default() },
        ),
        status_box: None,
    };
    let allow_asked = Setting {
        name: "Skip Claude's safety checks",
        does: "With full access, Claude only stops to ask about commands it flags as possibly destructive, like rm -rf on a path it can't see. This lets those run without asking.",
        control: hub_switch(
            hub,
            |settings| settings.allow_asked_in_full_access,
            |on| HubSettingsChange { allow_asked_in_full_access: Some(on), ..HubSettingsChange::default() },
        ),
        status_box: None,
    };
    let keep_in_menu_bar = Setting {
        name: "Keep running in the menu bar",
        does: "Closing the window or quitting leaves Roundhouse in the menu bar, showing this Mac's hub. Quit from there to quit.",
        control: Control::Switch {
            is_on: Box::new(|cx| Some(menu_bar::keeps_running(cx))),
            set: Rc::new(|on, cx| change(cx, |settings| settings.keep_in_menu_bar = Some(on))),
        },
        status_box: None,
    };
    // Only where the app has an item in the menu bar, which it doesn't on Windows or Linux yet.
    let in_menu_bar = menu_bar::SHOWS.then_some(keep_in_menu_bar);
    let settings = [always_expand_thinking].into_iter().chain(in_menu_bar).chain([keep_awake, allow_asked]).collect();
    Page { id: PageId::General, name: "General", icon: Lucide::Settings2, body: Body::Settings(settings) }
}

/// A switch for one of the hub's own settings: on as `says` reads them, and flipped by asking the hub for the change
/// `to` makes. It shows off and can't be flipped while there's no hub to ask, or until the hub has said.
fn hub_switch(hub: &OfHub, says: fn(&HubSettings) -> Option<bool>, to: fn(bool) -> HubSettingsChange) -> Control {
    let asked = hub.asking.as_ref().map(|asking| asking.hub.clone());
    let is_on = asked.as_ref().and(hub.records.hub_settings()).and_then(says);
    Control::Switch {
        is_on: Box::new(move |_| is_on),
        set: Rc::new(move |on, _| {
            let Some(asked) = &asked else { return };
            let change = to(on);
            // Nothing waits for the reply: the switch shows what the hub says, which it says to every client once it
            // has changed, and a hub that couldn't change it leaves the switch as it was.
            drop(asked.ask(HubConfigure { settings: change }));
        }),
    }
}
