// Hub defaults, local agent installations and the scripts each project runs on its providers.
use board::prelude::*;

fn hub_window(name: &str, label: &str) -> Part {
    part(label).of([screen(name).built("provider-settings").window().id(name)])
}

fn project_window(name: &str, label: &str) -> Part {
    part(label).of([screen(name).built("provider-order").window().id(name)])
}

fn provider_settings() -> Part {
    section("Choose the hub default").id("hub-default").of([
        says("Keep Provider settings above the connections. Its second line names the hub default, even when another connection is open. The picker inside offers providers available to every project. Keep Add provider in the page header."),
        says("Reserve connection icons in the list for failed and disconnected providers. Show Connected as plain text in the Status column. Keep the green check beside Connected in the provider details."),
        says("Show Local first when available. Separate it from the other providers with a thin divider. Sort the rest by display name, ignoring case. Use the same order in the default menus. Changing the default updates the summary and leaves the rows in place."),
        says("When both panes fit, open the hub default on entry and bring its row into view. Keep Provider settings visible as the connections scroll. In a narrow window, open each row on its own page. Use the same list even when Local is the only provider."),
        grid(3).gap(Space::XXLarge).of([
            hub_window("row-open", "Open Linux sandbox, the hub default"),
            hub_window("row-prefs", "Open Provider settings"),
            hub_window("row-prefs-menu", "Choose from providers available to every project"),
            hub_window("row-prefs-switched", "Change the hub default to Build farm"),
            hub_window("row-switched-release", "Inspect Release builds while Build farm stays the default"),
            hub_window("row-switched-home", "Return to Machine providers with Build farm open"),
            hub_window("row-open-small", "Start with the list in a narrow window"),
            hub_window("row-prefs-small", "Go back to the list from Provider settings"),
            part("Keep the list when Local is the only provider").of([screen("settings-local-alone").window()]),
        ]),
    ])
}

fn machines_window(name: &str, label: &str) -> Part {
    part(label).of([screen(name).built("machine-lines").window().id(name)])
}

fn project_machines() -> Part {
    section("Choose a provider for one project").id("provider-order").of([
        says("Show the providers the project can use, in the same order as on the hub. Keep Use hub default above the project’s choices. Projects that follow the hub pick up future default changes. Choosing a provider here affects new workspaces in this project."),
        says("Keep one divider under Default provider. Give Local the same drive icon and left inset as in the provider list. Space separates it from the picker and the table headings. Configure on hub opens General on Local."),
        says("Only providers with project settings appear under the size and image headings. They keep their workspace sizes, base image scripts and build history here. Omit the table when only Local is available."),
        grid(3).gap(Space::XXLarge).of([
            machines_window("free-page", "Follow the hub default"),
            machines_window("free-override-menu", "Keep Use hub default above the project’s choices"),
            machines_window("free-override", "Choose Release builds without moving it"),
            machines_window("free-override-narrow", "Keep Configure on hub above the columns in a narrow window"),
            machines_window("free-onlocal-only", "Show Local without a table when it’s the only provider"),
            machines_window("free-away", "Go straight to the table when Local is unavailable"),
        ]),
    ])
}

fn local_github() -> Part {
    section("Choose GitHub access on Local").id("local-github").of([
        says("Put both choices on General. Start with the hub computer’s Git settings. Show the logins for gh and SSH together when they match and separately when they differ."),
        says("Project accounts uses each project’s GitHub account for Git over HTTPS and for gh if installed. Show the hub default beside the choice. Name the project and login if one project uses another account, or give the count if several do."),
        says("The choice applies across projects when local workspaces start or restart. Git settings opens the hub’s accounts. Each project keeps its account picker on General."),
        grid(2).gap(Space::XXLarge).of([
            part("Compare the computer’s logins").of([screen("settings-providers-key-differs").window()]),
            part("Use Git without the GitHub CLI").of([screen("settings-providers-no-gh").window()]),
            part("Use the hub default with one exception").of([screen("settings-local-project-accounts").window()]),
            part("Go back to the list in a narrow window").of([screen("settings-local-project-accounts-narrow").window()]),
        ]),
    ])
}

fn local_installation() -> Part {
    section("Choose a local CLI for each agent").id("local-installation").of([
        says("Only Local has an Agent installations tab beside General. Open Local from Machine providers or Configure on hub to start on General. Follow Local installation from Agents to go straight to that agent’s picker."),
        says("Managed uses the version Roundhouse supplies. System uses the copy on the computer running the local worker, even on a paired device. Show the version when known and the system path when available. If the system copy goes missing, keep the choice visible and explain how to recover."),
        says("The choice applies to the next local launch of this agent across projects, including account checks, titles and model lookups. Running agents, other providers, logins and conversations stay as they are."),
        grid(3).gap(Space::XXLarge).of([
            part("Start from Codex on Mac Studio").of([screen("nav-team").built("agents-studio-link").window().id("from-codex")]),
            hub_window("row-cli", "Follow Local installation from Codex"),
            part("Open Local from Machine providers").of([screen("settings-providers").window()]),
            hub_window("row-cli-pick", "Compare the managed version with the system path"),
            hub_window("row-cli-system", "Change only Codex"),
            hub_window("row-cli-missing-small", "Keep System selected when Codex is missing"),
        ]),
    ])
}

fn scripts_window(name: &str) -> Part {
    screen(name).built("workspace-scripts").window().id(name)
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
            project_window("local-empty", "Start with the repository scripts after upgrading"),
            part("Set up every workspace").of([scripts_window("scripts-project")]),
            project_window("local-branch", "Use the provider ID to start a cache only on Linux sandbox"),
            part("Check the values for Linux sandbox").of([scripts_window("scripts-variables")]),
            part("Preview the same script on Local").of([scripts_window("scripts-variables-local")]),
            part("Copy the variable name or its value").of([scripts_window("scripts-variables-copy")]),
            part("Compare a second Microsandbox connection").of([scripts_window("scripts-variables-release-narrow")]),
            part("Copy the full project ID in a narrow window").of([scripts_window("scripts-variables-copy-narrow")]),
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
