use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;

use super::hub_lists::{Preference, Switches};
use super::{Body, Control, Page, PageId, Setting};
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
    Page { id: PageId::General, name: "General".into(), icon: Lucide::Settings2, body: Body::settings(settings) }
}

pub(super) fn hub(enabled: bool, switches: Option<&Switches>) -> Page {
    let control = |setting: Option<&Preference>| Control::HubSwitch(setting.filter(|_| enabled).cloned());
    let keep_awake = Setting {
        name: "Keep computer awake while agents are working",
        does: "The display still sleeps, and closing the lid still puts the computer to sleep.",
        control: control(switches.and_then(|s| s.keep_awake.as_ref())),
        status_box: None,
    };
    let browser = switches.and_then(|s| s.browser.as_ref()).map(|setting| Setting {
        name: "Let agents use a browser",
        does: "Agents can open the pages a fetch can't read, and click and type in them. Chrome is downloaded from Google and runs on the hub's computer. An agent in any workspace, even a sandboxed one, can open whatever that computer can, including its localhost and its local network. Chrome still stops a page on the internet from fetching from those.",
        control: control(Some(setting)),
        status_box: None,
    });
    let titles = switches.and_then(|s| s.title_updates.as_ref()).map(|setting| Setting {
        name: "Automatic titles",
        does: if setting.on {
            "Update workspace and chat titles as the work changes."
        } else {
            "Name each workspace and chat from its first prompt."
        },
        control: Control::TitleTiming { updates: setting.on, preference: enabled.then(|| setting.clone()) },
        status_box: None,
    });
    let settings = [keep_awake].into_iter().chain(browser).chain(titles).collect();
    Page { id: PageId::HubGeneral, name: "General".into(), icon: Lucide::Settings2, body: Body::settings(settings) }
}
