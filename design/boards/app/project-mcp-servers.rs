// A project supplies its workspaces with tools. The hub keeps each connection and its sign-in together.
use board::prelude::*;

fn accounts() -> Part {
    section("Two projects, two accounts").id("accounts").of([
        says("The project you select determines which servers you manage. Both projects use Linear at the same URL. Each has a separate account and can use the short name Linear."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("roundhouse uses a browser sign-in").of([screen("settings-mcp").id("project")]),
            part("signal-box uses its own key").of([screen("settings-mcp-other").id("other")]),
        ]),
        says("Use the chat card’s icon for each saved server. Prefer the server’s own artwork, as on Runbooks. Otherwise look up the saved URL, so Design files gets Figma’s logo. Site search has neither and gets the plug."),
        says("Each workspace gets its project’s tools. The plug in a chat also lists built-in servers and servers from the agent’s CLI. Those stay out of this page."),
    ])
}

fn adding() -> Part {
    section("Add a server").id("adding").of([
        says("Keep the project name visible in the dialog while the person enters credentials. Once the browser opens, show progress on that project so the person can switch away."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Before the first connection").of([screen("settings-mcp-none").id("empty")]),
            part("While the browser is open").of([screen("settings-mcp-waiting").id("waiting")]),
        ]),
        says("Approval finishes the original add even if the person switches projects. Cancelling leaves no server. If sign-in fails, reopen the original form with the name, URL and reason."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Use a key").of([screen("settings-mcp-key").id("key").cut(390, 70, 540, 520)]),
            part("No credentials").of([screen("settings-mcp-authentication").id("public").cut(390, 70, 540, 406)]),
            part("The check fails").of([screen("settings-mcp-key-refused").id("refused").cut(390, 70, 540, 568)]),
            part("The name is taken here").of([screen("settings-mcp-refused").id("conflict").cut(390, 70, 540, 476)]),
        ]),
        says("Try again and Add anyway keep the original project. Check the name agents will use against this project’s servers. A matching URL can mean a second account. A name used only in another project needs no warning."),
    ])
}

fn managing() -> Part {
    section("Manage a connection").id("manage").of([
        says("When the project sidebar is hidden, name the project below the page title. Before the first server is added, always explain which workspaces will get its tools."),
        says("Give Server and Host equal space up to the width of a settings form. Keep the status and menu together at the end. Below 640 points of list space, move the host under the name."),
        part("On a wide display").of([screen("settings-mcp-wide").id("wide")]),
        says("Open the menu on one row. A new sign-in updates this server."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Actions on Linear").of([screen("settings-mcp-menu").id("menu")]),
            part("A smaller window").of([screen("settings-mcp-narrow").id("narrow")]),
        ]),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Keep or replace a key").of([screen("settings-mcp-edit-key").id("edit").cut(390, 70, 540, 520)]),
            part("Remove one project’s connection").of([screen("settings-mcp-remove").id("remove").cut(390, 70, 540, 204)]),
        ]),
        says("Keep a key only for the same server. Changing to a different server requires a new key or sign-in. Keep the warning when a URL looks like it contains a key. Apps on the hub can see the URL."),
    ])
}

pub fn project_mcp_servers() -> Board {
    board("A project’s MCP servers").status(Status::Ready).of([
        says("Start in Settings, choose a project and add a server. Each server has one name, one URL and at most one key or sign-in. Different accounts are separate connections."),
        accounts(),
        section("Connect a server").id("connect").of([
            says("Add server opens a dialog for the selected project. To connect another project to the same service, open that project and add it there."),
            screen("settings-mcp-sign-in").id("add"),
        ]),
        adding(),
        managing(),
        section("Updating the hub").id("upgrade").of([
            says("The hub migration deletes every global MCP server and its saved key or sign-in. It keeps each project’s own servers, even on a hub with just one project. Add the removed services again where needed."),
            says("Refuse requests from older apps that would create a global server, including through browser sign-in. Ask the person to update the app. Never retry an add for one project as a global add."),
            screen("settings-mcp-older").id("older"),
        ]),
    ])
}
