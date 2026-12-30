// A project supplies its workspaces with tools. The hub keeps each connection and its sign-in together.
use board::prelude::*;
use client_ui::mcp_sign_in::Setup;
use client_ui::on_boards::{McpIssue, McpSignIn};

fn accounts() -> Part {
    section("Two projects, two accounts").id("accounts").of([
        says("The project you select determines which servers you manage. Both projects use Linear at the same URL. Each has a separate account and can use the short name Linear."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("roundhouse uses a browser sign-in").of([scene("settings-mcp").id("project")]),
            part("signal-box uses its own key").of([scene("settings-mcp-other").id("other")]),
        ]),
        says("Use the chat card’s icon for each saved server. Prefer the server’s own artwork, as on Runbooks. Otherwise look up the saved URL, so Design files gets Figma’s logo. Site search has neither and gets the plug."),
        says("Each workspace gets its project’s tools. The plug in a chat also lists built-in servers and servers from the agent’s CLI. Those stay out of this page."),
    ])
}

fn adding() -> Part {
    section("Add a server").id("adding").of([
        says("Keep the project name visible in the dialog while the person enters credentials. Once the browser opens, show progress on that project so the person can switch away."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Before the first connection").of([scene("settings-mcp-none").id("empty")]),
            part("While the browser is open").of([frame("waiting", client_ui::on_boards::sign_in_rows(McpSignIn::Waiting, 746))]),
        ]),
        says("Keep setup open through the initial checks. Explain any problem there. When Roundhouse asks the browser to open, close setup and mark the new server as a draft. Approval finishes the add even after a project switch."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Use a key").of([scene("settings-mcp-key").id("key").cut(390, 70, 540, 520)]),
            part("No credentials").of([scene("settings-mcp-authentication").id("public").cut(390, 70, 540, 406)]),
            part("The check fails").of([scene("settings-mcp-key-refused").id("refused").cut(390, 70, 540, 568)]),
            part("The name is taken here").of([scene("settings-mcp-refused").id("conflict").cut(390, 70, 540, 476)]),
        ]),
        says("Try again and Add anyway keep the original project. Check the name agents will use against this project’s servers. A matching URL can mean a second account. A name used only in another project needs no warning."),
    ])
}

fn approval() -> Part {
    section("Sign in from the server row").id("approval").of([
        says("Use one row for the attempt, even for the first server. While editing, show the proposed name and host in the existing row. Keep the saved connection until approval succeeds."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Starting from a saved server").of([frame("starting", client_ui::on_boards::sign_in_rows(McpSignIn::Starting, 746))]),
            part("After approval").of([frame("finishing", client_ui::on_boards::sign_in_rows(McpSignIn::Finishing, 746))]),
        ]),
        says("Waiting for approval reopens the same request. Give the words and arrow one target and one Tab stop. On hover or focus show the full approval host. Escape hides the hint and keeps focus. Never show the private link."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("A change of host").of([frame("editing", client_ui::on_boards::approval_host(look::shown_tooltip))]),
            part("In a smaller window").of([frame("compact", client_ui::on_boards::sign_in_rows(McpSignIn::Waiting, 432))]),
        ]),
        says("Back to setup ends the request and restores the choices without the previous error. Discard setup removes a new draft. Discard changes keeps the saved server. With no draft, offer Cancel sign-in."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Adding").of([frame("back", client_ui::on_boards::approval_menu(Some("accounts.google.com"), Some(Setup::Add), look::shown_menu))]),
            part("An add failed").of([frame("discard", client_ui::on_boards::approval_menu(None, Some(Setup::Add), look::shown_menu))]),
            part("An edit failed").of([frame("discard-edit", client_ui::on_boards::approval_menu(None, Some(Setup::Edit), look::shown_menu))]),
            part("Signing in again").of([frame("cancel", client_ui::on_boards::approval_menu(Some("accounts.google.com"), None, look::shown_menu))]),
        ]),
        says("Leave each project free to start its own sign-in in Settings or chat. Keep one active request per project. A failed draft stays with its row in this window and leaves other servers free to sign in. If two clients need the same port, explain the conflict only in the setup that couldn’t start."),
    ])
}

fn recovery() -> Part {
    section("When a new sign-in fails on a saved server").id("recovery").of([
        says("If approval expired and the server needs access, let the person start a fresh request from the whole status. Say what will happen on hover and focus. A timeout or disconnect alone doesn’t mean approval expired."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Start a new request").of([frame("expired", client_ui::on_boards::sign_in_rows(McpSignIn::Expired, 746))]),
            part("In a smaller window").of([frame("expired-compact", client_ui::on_boards::sign_in_rows(McpSignIn::Expired, 432))]),
        ]),
        says("Keep Signed in when the previous account still works. Open the warning to explain what failed and what to do next. Dismissal leaves the connection alone. When the setup needs a change, point to that change before offering another attempt."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The previous account still works").of([
                frame("connected", client_ui::on_boards::sign_in_rows(McpSignIn::StillConnected, 746)),
                frame("previous-account", client_ui::on_boards::sign_in_problem(McpIssue::Account)),
            ]),
            part("The client needs attention").of([
                frame("review", client_ui::on_boards::sign_in_rows(McpSignIn::Review, 746)),
                frame("permissions", client_ui::on_boards::sign_in_problem(McpIssue::Client)),
            ]),
        ]),
    ])
}

fn managing() -> Part {
    section("Manage a connection").id("manage").of([
        says("When the project sidebar is hidden, name the project below the page title. Before the first server is added, always explain which workspaces will get its tools."),
        says("Give Server and Host equal space up to the width of a settings form. Keep the status and menu together at the end. Below 640 points of list space, move the host under the name."),
        part("On a wide display").of([scene("settings-mcp-wide").id("wide")]),
        says("Open the menu on one row. A new sign-in updates this server."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Actions on Linear").of([scene("settings-mcp-menu").id("menu")]),
            part("A smaller window").of([scene("settings-mcp-narrow").id("narrow")]),
        ]),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Keep or replace a key").of([scene("settings-mcp-edit-key").id("edit").cut(390, 70, 540, 520)]),
            part("Remove one project’s connection").of([scene("settings-mcp-remove").id("remove").cut(390, 70, 540, 204)]),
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
            scene("settings-mcp-sign-in").id("add"),
        ]),
        adding(),
        approval(),
        recovery(),
        managing(),
        section("Updating the hub").id("upgrade").of([
            says("The hub migration deletes every global MCP server and its saved key or sign-in. It keeps each project’s own servers, even on a hub with just one project. Add the removed services again where needed."),
            says("Refuse requests from older apps that would create a global server, including through browser sign-in. Ask the person to update the app. Never retry an add for one project as a global add."),
            scene("settings-mcp-older").id("older"),
        ]),
    ])
}
