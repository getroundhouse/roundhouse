use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use protocol::client::admin::HubConfigure;
use protocol::model::{HubSettings, HubSettingsChange};

use super::{Body, Control, OfHub, Page, PageId, Setting};
use crate::menu_bar;
use crate::settings::{change, get};

pub(super) fn app() -> Page {
    let always_expand_thinking = Setting {
        name: "Always expand thinking",
        does: "Show what the agent thinks in full, rather than as a line to open.",
        control: Control::Switch {
            is_on: Box::new(|cx| Some(get(cx).always_expand_thinking)),
            set: Rc::new(|on, cx| change(cx, |settings| settings.always_expand_thinking = on)),
        },
        status_box: None,
    };
    let keep_in_menu_bar = Setting {
        name: menu_bar::SETTING,
        does: menu_bar::SETTING_DOES,
        control: Control::Switch {
            is_on: Box::new(|cx| Some(menu_bar::keeps_running(cx))),
            set: Rc::new(|on, cx| change(cx, |settings| settings.keep_in_menu_bar = Some(on))),
        },
        status_box: None,
    };
    // Only where the app has an item in the menu bar or the system tray, which it doesn't on Linux yet.
    let in_menu_bar = menu_bar::SHOWS.then_some(keep_in_menu_bar);
    let settings = [always_expand_thinking].into_iter().chain(in_menu_bar).collect();
    Page { id: PageId::General, name: "General".into(), icon: Lucide::Settings2, body: Body::Settings(settings) }
}

pub(super) fn hub(hub: &OfHub) -> Page {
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
    // Only where the hub says whether it's on, which a hub that can't run a browser doesn't.
    let browser = hub.records.hub_settings().is_some_and(|settings| settings.browser_on.is_some()).then(|| Setting {
        name: "Let agents use a browser",
        does: "Agents can open the pages a fetch can't read, and click and type in them. Chrome is downloaded from Google and runs on the hub's computer. An agent in any workspace, even a sandboxed one, can open whatever that computer can, including its localhost and its local network. Chrome still stops a page on the internet from fetching from those.",
        control: hub_switch(
            hub,
            |settings| settings.browser_on,
            |on| HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() },
        ),
        status_box: None,
    });
    // Only where the hub says whether it's on, which only a hub installed as a service does, since the app updates the
    // hub it starts, and leaves alone a hub someone runs themselves.
    let updates_itself = hub.records.hub_settings().is_some_and(|settings| settings.auto_update.is_some()).then(|| {
        Setting {
            name: "Update automatically",
            does: "Once there's a newer release, the hub updates and restarts as soon as nobody is using the app or a command with it. Agents at work keep going.",
            control: hub_switch(
                hub,
                |settings| settings.auto_update,
                |on| HubSettingsChange { auto_update: Some(on), ..HubSettingsChange::default() },
            ),
            status_box: None,
        }
    });
    let settings = [keep_awake, allow_asked].into_iter().chain(browser).chain(updates_itself).collect();
    Page { id: PageId::HubGeneral, name: "General".into(), icon: Lucide::Settings2, body: Body::Settings(settings) }
}

/// It shows off and can't be flipped while there's no hub to ask, or until the hub has said.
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
