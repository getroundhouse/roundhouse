// Hub defaults, local agent installations and the scripts each project runs on its providers.
use board::prelude::*;

fn provider_settings() -> Part {
    section("Choose the hub default").id("hub-default").of([
        says("Keep Provider settings above the connections. Its second line names the hub default, even when another connection is open. The picker inside offers providers available to every project. Keep Add provider in the page header."),
        says("Reserve connection icons in the list for failed and disconnected providers. Show Connected as plain text in the Status column. Keep the green check beside Connected in the provider details."),
        says("Show Local first when available. Separate it from the other providers with a thin divider. Beside the details, group connections by type and align each type’s fields. Sort types and names within each type alphabetically. The narrow list and default menus sort by name across types. Changing the default updates the summary and leaves the rows in place."),
        says("When both panes fit, open the hub default on entry and bring its row into view. Keep Provider settings visible as the connections scroll. In a narrow window, open each row on its own page. Use the same list even when Local is the only provider."),
        grid(3).gap(Space::XXLarge).of([
            part("Open Linux sandbox, the hub default").of([scene("provider-list").window().id("row-open")]),
            part("Open Provider settings").of([scene("provider-settings").window().id("row-prefs")]),
            part("Choose from providers available to every project").of([scene("provider-menu").window().id("row-prefs-menu")]),
            part("Change the hub default to Build farm").of([scene("provider-changed").window().id("row-prefs-switched")]),
            part("Inspect Release builds while Build farm stays the default").of([scene("provider-release").window().id("row-switched-release")]),
            part("Return to Machine providers with Build farm open").of([scene("provider-farm").window().id("row-switched-home")]),
            part("Start with the list in a narrow window").of([scene("provider-small").window().id("row-open-small")]),
            part("Go back to the list from Provider settings").of([scene("provider-settings-small").window().id("row-prefs-small")]),
            part("Keep the list when Local is the only provider").of([scene("settings-local-alone").window()]),
        ]),
    ])
}

fn project_machines() -> Part {
    section("Choose a provider for one project").id("provider-order").of([
        says("Show Local first, then the other providers the project can use by name. Keep Use hub default above the project’s choices. Projects that follow the hub pick up future default changes. Choosing a provider here affects new workspaces in this project."),
        says("Keep one divider under Default provider. Align Local’s drive icon with the server icons below. Space separates it from the picker and the table headings. Configure on hub opens General on Local."),
        says("Only providers with project settings appear under the size and image headings. Move Connection below each name when the columns would cut off distinguishing details. They keep their workspace sizes, base image scripts and build history here. Omit the table when only Local is available."),
        grid(3).gap(Space::XXLarge).of([
            part("Follow the hub default").of([scene("settings-machine-providers").window().id("free-page")]),
            part("Keep Use hub default above the project’s choices").of([scene("settings-project-default").window().id("free-override-menu")]),
            part("Choose Release builds without moving it").of([scene("project-override").window().id("free-override")]),
            part("Keep Configure on hub above the columns in a narrow window").of([scene("project-override-small").window().id("free-override-narrow")]),
            part("Show Local without a table when it’s the only provider").of([scene("settings-pages/machines-local").id("free-onlocal-only")]),
            part("Go straight to the table when Local is unavailable").of([scene("settings-pages/machines-away").id("free-away")]),
        ]),
    ])
}

fn local_github() -> Part {
    section("Choose GitHub access on Local").id("local-github").of([
        says("Open Local’s Credentials tab to choose a login, as the Local storage board shows. Start with the hub computer’s Git settings. Name their account in the picker when gh and SSH agree. When they differ, or gh needs attention, say so in the row’s note."),
        says("Project accounts uses each project’s GitHub account for Git over HTTPS and for gh if installed. Name the hub default in the picker. In the note, name the project and login if one project uses another account, or give the count if several do."),
        says("The choice applies across projects when local workspaces start or restart. Each project keeps its account picker on Credentials. The AWS access board shows the same choice for AWS."),
        grid(2).gap(Space::XXLarge).of([
            part("Compare the computer’s logins").of([scene("settings-providers-key-differs").window()]),
            part("Use Git without the GitHub CLI").of([scene("settings-providers-no-gh").window()]),
            part("Use the hub default with one exception").of([scene("settings-local-project-accounts").window()]),
            part("Go back to the list in a narrow window").of([scene("settings-local-project-accounts-narrow").window()]),
        ]),
    ])
}

fn local_installation() -> Part {
    section("Choose a local CLI for each agent").id("local-installation").of([
        says("Only Local has an Agent installations tab. It follows General and Credentials. Open Local from Machine providers or Configure on hub to start on General. Follow Local installation from Agents to go straight to that agent’s picker."),
        says("Managed uses the version Roundhouse supplies. System uses the copy on the computer running the local worker, even on a paired device. Show the version when known and the system path when available. If the system copy goes missing, keep the choice visible and explain how to recover."),
        says("The choice applies to the next local launch of this agent across projects, including account checks, titles and model lookups. Running agents, other providers, logins and conversations stay as they are."),
        grid(3).gap(Space::XXLarge).of([
            part("Start from Codex on Mac Studio").of([scene("agents-team").window().id("from-codex")]),
            part("Follow Local installation from Codex").of([scene("local-installations").window().id("row-cli")]),
            part("Open Local from Machine providers").of([scene("settings-providers").window()]),
            part("Compare the managed installation with the system path").of([scene("local-picker").window().id("row-cli-pick")]),
            part("Change only Codex").of([scene("local-system").window().id("row-cli-system")]),
            part("Keep System selected when Codex is missing").of([scene("local-missing").window().id("row-cli-missing-small")]),
        ]),
    ])
}

fn scripts() -> Part {
    section("Set up workspaces across providers").id("workspace").of([
        says("Set one setup script and one archive script for the project. Both run in the chosen repository on any provider. Leave either field empty to use the corresponding repository script."),
        says("After the upgrade, both project fields start empty. Roundhouse discards the setup and archive commands saved for individual providers, even when they match. Each step uses the repository script if there is one. Image scripts, builds, sizes and provider choices stay intact."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            says("Open Script variables to see the names and IDs of the project, hub and provider, plus the provider type. Both scripts receive these values. Use names in messages and IDs for conditions that should survive a rename."),
            says("The hub name comes from the computer running the hub, as it does when pairing a device. The hub ID belongs to the hub’s database. Two hubs on the same computer can have the same name and different IDs."),
            says("Choose a provider under “Preview for” to see its values. The project default and both scripts stay the same. In this example Linux sandbox and Release builds both use Microsandbox. Only Linux sandbox starts a cache."),
        ]),
        grid(4).gap(Space::XXLarge).of([
            part("Start with the repository scripts after upgrading").of([scene("project-scripts-empty").window().id("local-empty")]),
            part("Set up every workspace").of([scene("settings-workspace-scripts").window().id("scripts-project")]),
            part("Use the provider ID to start a cache only on Linux sandbox").of([scene("project-scripts").window().id("local-branch")]),
            part("Check the values for Linux sandbox").of([scene("script-variables").window().id("scripts-variables")]),
            part("Preview the same script on Local").of([scene("script-variables-local").window().id("scripts-variables-local")]),
            part("Copy the variable name or its value").of([scene("script-variables-copy").window().id("scripts-variables-copy")]),
            part("Compare a second Microsandbox connection").of([scene("script-variables-narrow").window().id("scripts-variables-release-narrow")]),
            part("Copy the full project ID in a narrow window").of([scene("script-project-copy").window().id("scripts-variables-copy-narrow")]),
        ]),
    ])
}

pub fn workspace_scripts() -> Board {
    board("Workspace scripts and Local").status(Status::Ready).of([
        says("Set a default provider and choose local agent installations on the hub. Each project chooses where its workspaces start and shares one pair of scripts across its providers."),
        provider_settings(),
        project_machines(),
        local_github(),
        local_installation(),
        scripts(),
    ])
}
