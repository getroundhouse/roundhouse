// Settings that change a preference, open a page or let someone compare records.
use board::prelude::*;
use client_ui::build_history::Layout as HistoryLayout;
use client_ui::on_boards::HistoryImage;

fn provider_layout() -> Part {
    section("Machine providers on the hub").id("space").of([
        says("Start one inset from the sidebar. When the list and the settings fit together, show both. Keep Local above a divider and the remaining providers in alphabetical order. The highlight says which provider is open. Provider settings shows the hub default and opens its picker, just as the settings row in Agents does."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Open the hub default first").of([screen("row-open").built("provider-settings").window()]),
            part("View Release builds while Linux sandbox stays the default").of([screen("row-release").built("provider-settings").window()]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Switch tabs with the list in view").of([screen("row-sizes").built("provider-settings").window()]),
            part("Keep the list with one provider and Add provider in the header").of([screen("settings-local-alone").window()]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("In a narrow window the whole row opens a page").of([screen("row-open-narrow").built("provider-settings").window()]),
            part("Go back to the list to switch providers").of([screen("row-sizes-narrow").built("provider-settings").window()]),
        ]),
        part("Keep the list beside the settings on a large display").of([screen("row-open-wide").built("provider-settings").window()]),
    ])
}

fn github_logins() -> Part {
    section("GitHub logins and running workspaces").id("github-logins").of([
        says("A name is a label. Providers can identify a connection with up to two details. Git shows the login method beside each username. Local compares the hub computer’s logins with the project accounts."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Two connections with the same name").of([screen("row-prefs-duplicate").built("provider-settings").window()]),
            part("Local on the selected hub").of([screen("settings-local-project-accounts").window()]),
            part("Choose the hub default").of([screen("settings-git-default").built("provider-finish").window()]),
        ]),
        says("General holds the project name and GitHub account. The project can follow the hub default or use a specific account. Save the choice immediately. If running workspaces would switch on their next start, show the count and an optional Apply now action under the setting."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Follow the hub or choose an account for this project").of([screen("settings-project-github").built("provider-finish").window()]),
            part("Account saved for this project").of([screen("settings-project-github-timing").built("provider-finish").window()]),
            part("New default account saved for this hub").of([screen("settings-git-account-timing").built("provider-finish").window()]),
        ]),
    ])
}

fn row_uses() -> Part {
    section("What a click means").id("row-uses").of([
        says("Keep each page’s heading, action and first row aligned. Within a section, let the action determine which part responds."),
        grid(2).gap(Space::XXLarge).of([
            part("Change a preference").of([
                screen("settings").built("settings-consistent").window(),
                says("Keep the explanation close to its label and the control at the end. Only the control takes the click.").width(700),
            ]),
            part("Open a destination").of([
                screen("free-page").built("machine-lines").window(),
                says("A chevron and a full row hover say the whole row opens a page. Local has a separate action that opens its settings on the hub.").width(700),
            ]),
            part("Select an item").of([
                screen("row-release").built("provider-settings").window(),
                says("Keep the selected row highlighted while its details are visible. Selecting a provider leaves the hub default alone.").width(700),
            ]),
            part("Compare records").of([
                screen("settings-build-history").built("settings-consistent").window(),
                says("Keep comparable values in columns, with one menu at the end. A record has no chevron or full row hover.").width(700),
            ]),
            part("Give details a second line").of([
                screen("settings-build-history").built("layout-room-small").window(),
                says("When the pane narrows, keep the name, status and menu in place. Move supporting values beneath the name.").width(700),
            ]),
            part("Keep help readable").of([
                screen("settings-mcp").built("settings-consistent").window(),
                says("Use more room for records when their fields need it. Stop the introductory copy sooner so a line is easy to read.").width(700),
            ]),
        ]),
    ])
}

fn editing() -> Part {
    section("Changing a setting").id("edits").of([
        says("A switch or picker applies immediately. A name stays a draft until Save or Return. Moving focus alone never renames anything. Scripts keep their own save and build actions."),
        grid(2).gap(Space::XXLarge).of([
            part("Name a project").of([screen("settings-project-rename").built("settings-consistent").window()]),
            part("Name a provider on the hub").of([screen("row-rename").built("provider-settings").window()]),
            part("Choose the default above the list").of([screen("settings-git-default").built("settings-consistent").window()]),
            part("Open a short form in a dialog").of([screen("row-add").built("provider-settings").window()]),
            part("Connect a GitHub account").of([screen("settings-git-choosing").built("settings-consistent").window()]),
            part("Edit a server beside the list").of([screen("settings-mcp-edit-key").built("settings-consistent").window()]),
        ]),
        says("Put the main action beside the page title. When a connection takes several steps, keep the records beside the form. Move the form above them when both no longer fit. In Agents, each row opens a page at that width, as the Agents in Settings board shows. From Machines, name the hub in links that leave the project."),
    ])
}

pub fn settings_rows() -> Board {
    board("Rows in Settings").status(Status::Exploring).of([
        says("A settings page can combine preferences, destinations, selections and records. A shared left edge keeps the page in place as the activity changes."),
        provider_layout(),
        github_logins(),
        row_uses(),
        editing(),
        decided("2026-12-13", "A · One menu per build keeps actions in a consistent place. The latest log stays on Base image.").name("Q1 · Where the actions go"),
        decided("2026-12-13", "B · Align status, duration and disk use. Keep the build reason, age and revisions together.").name("Q2 · How builds line up"),
        decided(
            "2026-12-14",
            "C · Keep the selected provider beside its settings so people can switch without going back. Open a lone provider directly. In narrow windows, open a separate page.",
        )
        .name("Q4 · Layout for Machine providers"),
        decided("2026-12-17", "Keep the list even with one provider so navigation works the same way as in Agents.").name("Q4 · One provider"),
        section("What the menu offers").id("menus").of([
            says("View build log opens the output under the build. Roll back and Delete image each ask you to confirm. Deleting the image in use tells you which image takes over or when Roundhouse will build again."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Failed or removed").of([frame("log-only", client_ui::on_boards::image_actions(HistoryImage::Failed, look::shown_menu))]),
                part("In use").of([frame("in-use", client_ui::on_boards::image_actions(HistoryImage::Current, look::shown_menu))]),
                part("Available").of([frame("available", client_ui::on_boards::image_actions(HistoryImage::Available, look::shown_menu))]),
            ]),
        ]),
        section("Comparing builds").id("columns").of([
            says("A rebuild can fail while an earlier image stays in use. Disk use and duration have their own columns when there’s room."),
            frame("build-columns", client_ui::on_boards::build_rows(HistoryLayout::Columns)),
        ]),
        section("With less room").id("narrow").of([
            says("Keep the status and menu in place. Let the details wrap underneath the build before dropping useful information."),
            frame("build-narrow", client_ui::on_boards::build_rows(HistoryLayout::Narrow)),
        ]),
        section("Settings in context").id("windows").of([
            says("Hub, project and app pages start at the same inset from their navigation. Help stays close to the label even when a table needs more room."),
            grid(2).gap(Space::XXLarge).of([
                screen("settings").built("settings-consistent").window(),
                screen("row-open").built("provider-settings").window(),
                screen("row-sizes").built("provider-settings").window(),
                screen("free-page").built("machine-lines").window(),
                screen("settings-build-history").built("settings-consistent").window(),
                screen("nav-auto-home").built("agents-one-row").window(),
                screen("settings-git").built("settings-consistent").window(),
                screen("settings-mcp").built("settings-consistent").window(),
                screen("settings-project-general").built("settings-consistent").window(),
                screen("settings-project").built("settings-consistent").window(),
                screen("settings-local-project-accounts").window(),
                screen("settings-notifications").built("settings-consistent").window(),
                screen("settings-permissions").built("settings-consistent").window(),
                screen("settings-voice").built("settings-consistent").window(),
                screen("nav-low").built("agents-one-row").window(),
            ]),
        ]),
    ])
}
