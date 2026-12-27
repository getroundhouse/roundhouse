// What macOS lets agents do on a hub's Mac, in that hub's settings.
use board::prelude::*;

fn window(label: &'static str, id: &'static str, name: &'static str) -> Part {
    part(label).of([scene(name).window().id(id)])
}

fn pages() -> Part {
    section("On this Mac").id("this-mac").of([
        says("The page shows how each permission stands and never asks by itself. A row that needs you gives the path in System Settings and the app to allow, since macOS lists some under Roundhouse and others under Roundhouse Hub. Full Disk Access and Control other apps say how to add the app, since macOS 27.3 lists neither until you do. Once it’s allowed, the row says only that. The paths are what macOS 27.3 calls them in English. If you’ve switched Roundhouse off in Login Items, every row says Roundhouse."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            window("Before you allow them", "off", "settings-hub-permissions"),
            window("Everything allowed", "allowed", "settings-hub-permissions-allowed"),
        ]),
        says("Control other apps shows only while Computer use is on. macOS never asks about it. Its line asks for full access, since choosing apps means a trip to System Settings for each new one. The hub checks it as Settings opens, which is what puts Roundhouse Hub under Recently Requested. Run in the background shows only for the hub this app starts. Local Network always says where to go, since macOS asks when an agent first needs it and doesn’t say what you answered."),
    ])
}

fn another_mac() -> Part {
    section("On another Mac").id("another-mac").of([
        says("The hub reads its own Mac and any app connected to it shows the answer. Each row says where to go on that Mac, with no button to open it."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            window("Before you allow them", "studio", "settings-hub-permissions-studio"),
            window("Everything allowed", "studio-allowed", "settings-hub-permissions-studio-allowed"),
        ]),
        says("A hub on Linux or Windows has no Permissions page. Neither has one that’s too old to say."),
    ])
}

fn app_settings() -> Part {
    section("What stays in App settings").id("app-settings").of([
        says("Full Disk Access, Screen Recording and Run in the background are about agents, so they’re only on the hub’s page. Control other apps is on both, because dictating into other apps needs it for Roundhouse and Computer use needs it for Roundhouse Hub. Dictate in other apps gives the same line when it’s off."),
        scene("settings-permissions").window().id("app-page"),
    ])
}

pub fn hub_permissions() -> Board {
    board("A Mac hub’s permissions").status(Status::Ready).of([
        says("Agents run on the hub’s Mac, so that hub’s settings show what macOS lets them do there."),
        pages(),
        another_mac(),
        app_settings(),
    ])
}
