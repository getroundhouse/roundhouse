// Shared machine providers and each project’s machines on Mac Studio.
use board::prelude::*;
use client_ui::on_boards::ProviderView;

fn settings(id: &'static str, page: ProviderView) -> Part {
    holder(id, client_ui::on_boards::machine_providers(page, look::shown_menu, look::shown_dialog)).of([scene("sidebar-on-studio").cut(0, 0, 289, 80)])
}

fn provider_software() -> Part {
    section("Exploration · Provider downloads").id("future-software").of([
        says("These examples explore a future catalog beyond the Workspace scripts and Local design. One installation on the hub can serve several named connections. Add provider and Browse providers lead to the same choices. Installing software leaves connections and defaults alone. Amazon EC2 illustrates a possible download."),
        grid(3).gap(Space::XXLarge).of([
            part("See which software the hub has installed").of([settings("row-future-prefs", ProviderView::Installed)]),
            part("Set up another connection or install software").of([settings("row-future-browse", ProviderView::Browse)]),
            part("See an installation with no connections yet").of([settings("row-future-prefs-installed", ProviderView::Downloaded)]),
        ]),
    ])
}

pub fn machine_providers() -> Board {
    board("Machine providers and project machines").status(Status::Exploring).of([
        says("Configure each connection once in Machine providers. Open Machines under a project to choose where it runs and prepare its workspaces. The Workspace scripts and Local board shows the hub default, provider order and how to choose a local installation for each agent."),
        section("Sharing a connection").id("shared-settings").of([
            says("Set up a machine provider once on Mac Studio. The hub default must be available to all projects. A project can choose a different provider."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("See the hub default in Provider settings").of([scene("provider-list").window().id("row-open")]),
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
            says("The hub lists all providers, including those limited to one project. Removing an unused connection clears its image scripts and size settings. Each project keeps its workspace scripts. Projects that used it as their default follow the hub default again."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("See who has access").of([scene("provider-narrow").window().id("row-open-narrow")]),
                part("Choose from shared providers").of([scene("provider-menu").window().id("row-prefs-menu")]),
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
            says("Choose the default separately from editing a provider. Use hub default follows future changes on Mac Studio."),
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
            says("Each project chooses a workspace size and prepares an image on providers that offer them. Setup and archive scripts apply across providers. Local runs directly on the hub’s computer, so Configure on hub opens its shared settings."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Check the size in Machines").of([settings("resized", ProviderView::Resized)]),
                part("The same image stays in use").of([settings("history", ProviderView::History)]),
            ]),
        ]),
        provider_software(),
    ])
}
