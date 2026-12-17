// The same window and the same hub switcher, from workspaces through to one project's image script.
use board::prelude::*;
use client_ui::on_boards::{Build, ProviderPage, SettingsPage};

fn settings(id: &'static str, page: SettingsPage) -> Part {
    holder(id, client_ui::on_boards::settings_window(page)).of([screen("sidebar-on-home").cut(0, 0, 289, 80)])
}

// For the studio build of sidebar-on-home, the gallery takes OnAPairedHub before clicking Home.
// The paired fixture uses the menu’s name for the hub, Mac Studio.
fn on_studio(id: &'static str, page: SettingsPage) -> Part {
    holder(id, client_ui::on_boards::settings_window(page).on_studio()).of([screen("sidebar-on-home").built("studio").cut(0, 0, 289, 80)])
}

fn switching() -> Part {
    section("Switch hubs from a project").id("switching").of([
        says("The switcher changes the hub for the whole window. Settings stays open. On your first visit to another hub from a project, choose a project there, even if the same name appears on both hubs."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Open the same menu as above Home").of([holder("menu", client_ui::on_boards::settings_window(SettingsPage::SwitchingHubs)).of([screen("hub-switcher-menu").cut(0, 0, 289, 231)])]),
            part("Choose Mac Studio for the first time").of([on_studio("studio", SettingsPage::StudioProjects)]),
        ]),
        says("Choose This Mac again to return to the image you left. If that project is gone, show this hub’s projects. Closing Settings takes you to the selected hub’s workspaces."),
    ])
}

pub fn settings_navigation() -> Board {
    board("Settings navigation").status(Status::ReadyForReview).of([
        says("App settings apply to this device across all hubs. The selected hub owns its projects and offers their machine providers. The hub switcher stays in the same place as above Home."),
        decided(
            "2026-12-12",
            "C · Opening a project adds a middle column. The hub’s pages and other projects stay in reach while you work on the selected project.",
        )
        .name("Q1 · Where the project’s pages go"),
        decided(
            "2026-12-12",
            "C3 · The middle column lists Repositories and Machine providers. Provider names, sizes and build results belong on the right so the navigation stays short as providers are added.",
        )
        .name("Q2 · What the project column holds"),
        decided(
            "2026-12-13",
            "D2 · App settings gets its own row below search and opens its pages in the middle column. The separate row shows that these preferences affect only the app on this device. The selected hub’s pages stay visible above its projects.",
        )
        .name("Q3 · Where app settings belong"),
        decided(
            "2026-12-16, #4059",
            "B · This device is a heading like Hub settings and Projects. All three sections keep the same layout even in the narrowest sidebar.",
        )
        .name("Q4 · How App settings sits below search"),
        section("Open Settings").id("sidebar").of([
            says("Give search 16 points of space above and below. Highlight App settings while one of its pages is open, as a project’s row is, and the open page in the middle column."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("The usual width").of([screen("settings").cut(0, 0, 510, 560)]),
                part("The narrowest sidebar").of([screen("settings-sidebar-narrow").cut(0, 0, 220, 560)]),
            ]),
        ]),
        section("Keep the current page in view").id("narrow").of([
            says("Reserve 480 points for the page including its margins. Below 920 points, list the project or app pages in the first column. All settings returns to search, hubs and projects."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("One sidebar").of([screen("settings-mcp-one-sidebar")]),
                part("Below 700 points").of([screen("settings-mcp-smallest")]),
                part("Back to the project").of([screen("settings-project-smallest")]),
            ]),
            says("When the page fills the window, Back opens its list. Keep the current page and its edits as the window changes size. Search always opens the full list."),
        ]),
        section("From a project to app settings").id("device").of([
            says("Choose App settings to open General. The hub’s pages and projects stay in place, so you can choose roundhouse to return to the project."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("A project on Mac Studio").of([on_studio("row-project", SettingsPage::Provider(ProviderPage::Image(Build::Ready)))]),
                part("App settings on this device").of([on_studio("row-app", SettingsPage::App)]),
            ]),
        ]),
        section("From the hub to a project").id("scope").of([
            says("Choose Available providers under Hub settings to see what the hub offers. Choose roundhouse in the sidebar to open the project’s settings."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Providers on this hub").of([settings("hub", SettingsPage::HubProviders)]),
                part("Repositories in roundhouse").of([settings("repositories", SettingsPage::Repositories)]),
            ]),
        ]),
        section("A project’s machine providers").id("providers").of([
            says("Choose Machine providers to see this project’s setup on each provider. Open Linux sandbox to see its image. Machine providers stays selected. All machine providers takes you back to the list."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("All eight providers for roundhouse").of([settings("provider-list", SettingsPage::ProviderList)]),
                part("The image for Linux sandbox").of([settings("image", SettingsPage::Provider(ProviderPage::Image(Build::Ready)))]),
            ]),
        ]),
        switching(),
        section("Switch hubs in app settings").id("app-switch").of([
            says("The selected hub and project list change. The app page and its values stay the same."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("With This Mac selected").of([settings("app", SettingsPage::App)]),
                part("With Mac Studio selected").of([on_studio("app-studio", SettingsPage::App)]),
            ]),
        ]),
    ])
}
