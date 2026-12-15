// Shared machine providers and each project’s machines on Mac Studio.
use board::prelude::*;
use client_ui::on_boards::ProviderView;

fn settings(id: &'static str, page: ProviderView) -> Part {
    holder(id, client_ui::on_boards::machine_providers(page, look::shown_menu, look::shown_dialog)).of([screen("sidebar-on-home").built("studio").cut(0, 0, 289, 80)])
}

pub fn machine_providers() -> Board {
    board("Machine providers and project machines").status(Status::ReadyForReview).of([
        says("Configure each connection once in Machine providers. Open Machines under a project to choose where it runs and prepare its workspaces."),
        section("Sharing a connection").id("shared-settings").of([
            says("Set up a machine provider once on Mac Studio. The hub default must be available to all projects. A project can choose a different provider."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("The hub and its default").of([settings("hub", ProviderView::Hub)]),
                part("Check the shared connection").of([settings("connection", ProviderView::Connection)]),
            ]),
        ]),
        section("Reusable machine sizes").id("saved-sizes").of([
            says("A named size belongs to the provider. Adding one gives every project another choice and leaves each default alone."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Choose the provider default").of([settings("sizes", ProviderView::Sizes)]),
                part("Save a size for everyone").of([settings("savesize", ProviderView::SaveSize)]),
                part("The default stays at Standard").of([settings("saved", ProviderView::Saved)]),
            ]),
        ]),
        section("A dedicated account").id("dedicated-account").of([
            says("These AWS accounts illustrate a provider with a login and a region. The connection belongs to the hub even when only one project uses it. Each project chooses its GitHub account in General."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Choose a provider type").of([settings("kind", ProviderView::Kind)]),
                part("Choose who can use the connection").of([settings("availability", ProviderView::Availability)]),
                part("Limit Release builds to roundhouse").of([settings("add", ProviderView::Add)]),
                part("Correct a permission problem").of([settings("denied", ProviderView::Denied)]),
                part("Test the connection again").of([settings("tested", ProviderView::Tested)]),
            ]),
        ]),
        section("Review access on the hub").id("manage-account").of([
            says("The hub lists all providers, including those limited to one project. Removing an unused connection clears its scripts and size settings. Projects that used it as their default follow the hub default again."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("See who has access").of([settings("shared", ProviderView::Shared)]),
                part("Choose from shared providers").of([settings("hubdefault", ProviderView::HubDefault)]),
                part("Check a dedicated account").of([settings("account", ProviderView::Account)]),
                part("Remove an unused provider").of([settings("remove", ProviderView::Remove)]),
            ]),
        ]),
        section("Two projects on the same hub").id("project-access").of([
            says("Each project sees the providers it can use. Linux sandbox has a ready image for roundhouse and no image yet for timetable."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("The roundhouse project").of([settings("setup", ProviderView::Setup)]),
                part("The timetable project").of([settings("other", ProviderView::Other)]),
            ]),
        ]),
        section("Choose where workspaces start").id("pick-default").of([
            says("Opening a provider lets you edit that project’s setup. Changing the default is a separate action. Use hub default follows future changes on Mac Studio."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Follow the hub or pick a provider").of([settings("default", ProviderView::Default)]),
                part("Choose Release builds for roundhouse").of([settings("dedicated", ProviderView::Dedicated)]),
            ]),
        ]),
        section("Give one project more memory").id("size-override").of([
            says("Today changing size starts a build. Here Linux sandbox starts different sizes from one image. A custom size applies only to new workspaces in this project, where the provider supports it."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Start with the provider default").of([settings("image", ProviderView::Image)]),
                part("Choose a saved or custom size").of([settings("size", ProviderView::Size)]),
                part("Enter CPU and memory for this project").of([settings("custom", ProviderView::Custom)]),
                part("Keep the image and change the size").of([settings("larger", ProviderView::Larger)]),
            ]),
        ]),
        section("What stays with the project").id("per-provider").of([
            says("Images, build history and scripts belong to a project on a particular provider. Local runs directly on the hub’s computer."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Check the size in Machines").of([settings("resized", ProviderView::Resized)]),
                part("The same image stays in use").of([settings("history", ProviderView::History)]),
                part("Scripts for Linux sandbox").of([settings("scripts", ProviderView::Scripts)]),
                part("Local only needs scripts").of([settings("local", ProviderView::Local)]),
            ]),
        ]),
    ])
}
