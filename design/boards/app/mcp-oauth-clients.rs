// Find a saved OAuth client in project settings or choose one when connecting a server.
use board::prelude::*;
use client_ui::on_boards::{ClientExample as App, ClientScene as Scene, ClientTask as Task};

fn dialog(id: &'static str, scene: Scene) -> Part {
    frame(id, client_ui::on_boards::oauth_clients(scene, look::shown_dialog))
}

fn example(title: &'static str, id: &'static str, scene: Scene) -> Part {
    part(title).of([dialog(id, scene)])
}

fn pair(id: &'static str, left: Part, right: Part) -> Part {
    across().id(id).gap(Space::XXLarge).align(Align::Start).pad(Space::XLarge).fill(Color::pane()).of([left, right])
}

fn management() -> Part {
    section("Manage saved clients").id("management").of([
        says("In project settings, open MCP servers. Show OAuth clients beside Add server when the project has saved registrations. Only connecting a server can add one."),
        screen("oauth-project").id("project"),
        pair(
            "browse",
            example("1   Choose a provider", "providers", Scene::Providers),
            example("2   Choose a Google client", "google", Scene::Google),
        ),
        says("Group clients by exact verified issuer. Use a familiar provider name when known. Otherwise show the domain and any issuer path. Two issuers on the same host stay separate."),
        says("Keep IDs on one line in lists and OAuth settings. Show the full ID on hover and to assistive apps. In the client editor and confirmations, show the whole ID with a copy button. Always use the original value when copying."),
        pair(
            "rotation",
            example("3   Edit Office", "office", Scene::Edit(App::Office)),
            example("4   Replace the secret for both servers", "rotate", Scene::Rotate(App::Office)),
        ),
        says("A name belongs to this project. The issuer and ID stay fixed. Show a saved secret as a fixed number of dots beside Replace secret. Leave the whole row out for clients without a secret."),
        says("Show the number of servers that use this client. Ask again if a server joins or leaves before confirmation."),
        pair(
            "single",
            example("Edit Archive", "archive", Scene::Edit(App::Archive)),
            example("Only one server uses it", "rotate-archive", Scene::Rotate(App::Archive)),
        ),
    ])
}

fn slack() -> Part {
    section("A provider with an unused client").id("unused").of([
        says("The project once had a test server. Its Slack app, Staging, is available for reuse. In this example all three Slack clients are public and have no secret to replace."),
        pair(
            "browse-slack",
            example("1   Choose Slack", "slack-providers", Scene::Providers),
            example("2   Find Staging by name", "slack", Scene::Slack),
        ),
        pair(
            "public",
            example("Internal is shared", "internal", Scene::Edit(App::Internal)),
            example("External has one connection", "external", Scene::Edit(App::External)),
        ),
        pair(
            "comparison",
            example("In use", "in-use", Scene::Edit(App::Office)),
            example("Available to remove", "unused-client", Scene::Edit(App::Staging)),
        ),
        says("Keep Remove client in the same place. The list shows the count. Use the same short explanation above the disabled button for any number of servers."),
        pair(
            "removal",
            example("3   Click Remove client", "staging", Scene::Edit(App::Staging)),
            example("4   Confirm removal from this project", "remove", Scene::Remove),
        ),
        says("Recheck before removing. If a server now uses the client, return to the editor with removal disabled. Otherwise return to the shorter list. If the provider has no clients left, return to the providers that remain."),
        pair(
            "removed",
            example("Staging no longer appears", "active-slack", Scene::ActiveSlack),
            example("Back shows the new count", "after-removal", Scene::AfterRemoval),
        ),
    ])
}

fn setup() -> Part {
    section("Connect a server").id("setup").of([
        says("OAuth settings already knows the issuer. Skip the provider list. These examples start after choosing permissions. Each saved registration appears once, even when several servers use it."),
        pair(
            "start",
            example("Add Calendar", "calendar", Scene::Settings(Task::Calendar)),
            example("Add Slack Design", "design", Scene::Settings(Task::Slack)),
        ),
        pair(
            "choose",
            example("Choose a Google client", "choose-google", Scene::Choose(Task::Calendar)),
            example("Choose a Slack client", "choose-slack", Scene::Choose(Task::Slack)),
        ),
        pair(
            "picked",
            example("Use Office", "calendar-office", Scene::Use(Task::Calendar, App::Office)),
            example("Reuse Staging", "design-staging", Scene::Use(Task::Slack, App::Staging)),
        ),
        pair(
            "slack-choices",
            example("Use Internal", "design-internal", Scene::Use(Task::Slack, App::Internal)),
            example("Use External", "design-external", Scene::Use(Task::Slack, App::External)),
        ),
        pair(
            "google-choices",
            example("Use Archive", "calendar-archive", Scene::Use(Task::Calendar, App::Archive)),
            example("Or enter a new client", "empty", Scene::Empty),
        ),
        pair(
            "new",
            example("Name the new client Planning", "filled", Scene::Filled),
            example("Done returns to the draft", "entered", Scene::Entered),
        ),
        pair(
            "review",
            example("After sign-in, open OAuth clients", "after-setup", Scene::AfterSetup),
            example("Planning is now available to other servers", "planning", Scene::WithPlanning),
        ),
        says("Use or Done returns to the same draft. The new client appears in the project only after sign-in succeeds. An existing ID for the same issuer leads back to its row. Keep saved secrets private."),
        pair(
            "edit",
            example("Gmail has a saved choice", "gmail", Scene::Settings(Task::Gmail)),
            example("Edit marks the current client", "edit-google", Scene::Choose(Task::Gmail)),
        ),
        pair(
            "scope",
            example("Switch only Gmail to Archive", "gmail-archive", Scene::Use(Task::Gmail, App::Archive)),
            part("Or rotate Office for both servers").of([frame("edit-rotate", client_ui::on_boards::mcp_oauth(client_ui::on_boards::OAuthView::Replace, look::shown_dialog))]),
        ),
    ])
}

pub fn mcp_oauth_clients() -> Board {
    board("OAuth clients by provider").status(Status::Ready).of([
        says("Six MCP servers in roundhouse use two Google clients and two Slack clients. A third Slack client is unused. Names and IDs identify the apps. Accounts, permissions and tokens belong to each connection."),
        management(),
        slack(),
        setup(),
    ])
}
