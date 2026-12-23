use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use protocol::client::switches::{HubSwitchesClient, Switch, Switches};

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

pub(super) fn hub(hub: &OfHub, switches: Option<(Option<client_core::Round>, Switches)>) -> Page {
    let control = |setting| {
        let round = switches.and_then(|(round, _)| round);
        let asked = hub.asking.as_ref().zip(round).map(|(asking, round)| (asking.hub.clone(), round));
        let is_on = asked.as_ref().and(switches).and_then(|(_, s)| s.value(setting));
        Control::Switch {
            is_on: Box::new(move |_| is_on),
            set: Rc::new(move |on, _| {
                if let Some((hub, round)) = &asked {
                    drop(hub.send_on(*round, |api: HubSwitchesClient| api.set(setting, on)));
                }
            }),
        }
    };
    let keep_awake = Setting {
        name: "Keep computer awake while agents are working",
        does: "The display still sleeps, and closing the lid still puts the computer to sleep.",
        control: control(Switch::KeepAwake),
        status_box: None,
    };
    let browser = switches.and_then(|(_, s)| s.browser_on).map(|_| Setting {
        name: "Let agents use a browser",
        does: "Agents can open the pages a fetch can't read, and click and type in them. Chrome is downloaded from Google and runs on the hub's computer. An agent in any workspace, even a sandboxed one, can open whatever that computer can, including its localhost and its local network. Chrome still stops a page on the internet from fetching from those.",
        control: control(Switch::Browser),
        status_box: None,
    });
    let updates_itself = switches.and_then(|(_, s)| s.auto_update).map(|_| Setting {
        name: "Update automatically",
        does: "Once there's a newer release, the hub updates and restarts as soon as nobody is using the app or a command with it. Agents at work keep going.",
        control: control(Switch::AutomaticUpdates),
        status_box: None,
    });
    let settings = [keep_awake].into_iter().chain(browser).chain(updates_itself).collect();
    Page { id: PageId::HubGeneral, name: "General".into(), icon: Lucide::Settings2, body: Body::Settings(settings) }
}
