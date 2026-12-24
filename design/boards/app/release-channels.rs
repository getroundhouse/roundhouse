// Updates for this device and the selected hub.
use board::prelude::*;

pub fn release_channels() -> Board {
    board("Updates").status(Status::Ready).of([
        says("See what’s installed, check for an update and choose how often to get changes. Stable is the default."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            section("On this device").id("device").of([
                says("Open Updates at the bottom of App settings. The app and the hub it starts always update together, even when you’re connected to a different hub."),
                scene("settings-updates").window().id("app"),
            ]),
            section("On Mac Studio").id("service").of([
                says("A service has its own channel for everyone who uses it. Turning off automatic updates leaves the channel available."),
                scene("settings-hub-updates").window().id("hub"),
            ]),
        ]),
        section("From one release to the next").id("flow").of([
            says("Choosing a channel saves it and checks for updates right away. Keep the installed version until a newer release is ready."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Choosing a channel").of([scene("channel-menu").window().cut(510, 0, 810, 520).id("menu")]),
                part("Switching to Stable").of([scene("ahead-of-stable").window().cut(510, 0, 810, 440).id("ahead")]),
            ]),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Ready to restart").of([scene("settings-update-ready").window().cut(510, 0, 810, 440).id("ready")]),
                part("A hub started by hand").of([scene("manual-updates").window().cut(290, 0, 1030, 440).id("manual")]),
            ]),
        ]),
        section("While you work").id("shortcuts").of([
            says("Click the app version for App settings → Updates. Switching hubs leaves the shortcut alone. Find the selected hub’s version under Hub settings → Updates."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("App version").of([scene("conversation").window().cut(0, 816, 290, 44).id("app-version")]),
                part("App updates").of([scene("app-version-link").window().cut(0, 816, 290, 44).id("hovered")]),
                part("During a hub update").of([scene("studio-updating").window().cut(0, 0, 290, 84).id("switcher")]),
            ]),
        ]),
    ])
}
