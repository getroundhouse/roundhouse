// A person supplies an OAuth client while connecting an MCP server to a project.
use board::prelude::*;
use client_ui::on_boards::{OAuthExample, OAuthPermissions, OAuthView};

fn dialog(id: &'static str, view: OAuthView) -> Part {
    frame(id, client_ui::on_boards::mcp_oauth(view, look::shown_dialog))
}

fn step(title: &str, action: &str, scene: Part) -> Part {
    stack().width(512).gap(Space::Medium).of([
        text(title).canvas(Canvas::Part).ink(Color::text()),
        scene,
        text(action).width(512).canvas(Canvas::Headline).ink(Color::current()),
    ])
}

fn pair(id: &str, first: Part, next: Part) -> Part {
    across()
        .id(id)
        .gap(Space::XLarge)
        .align(Align::Start)
        .pad(Space::XLarge)
        .fill(Color::pane())
        .of([first, text("→").canvas(Canvas::Part).ink(Color::current()), next])
}

fn overview() -> Part {
    section("One place to review sign-in").id("overview").of([
        says("OAuth settings always shows the client first, then this server’s permissions, then the addresses. Each row opens its own editor. Only the bottom sign-in button opens a browser."),
        across().id("states").gap(Space::XLarge).align(Align::Start).pad(Space::XLarge).fill(Color::pane()).of([
            step(
                "No saved client",
                "Add the client details when you’re ready. You can pick permissions first.",
                dialog("drive-settings", OAuthView::Settings(OAuthExample::Drive)),
            ),
            step(
                "Adding Gmail",
                "Review the one match. Choosing it shares the application with Drive.",
                dialog("gmail-settings", OAuthView::Settings(OAuthExample::Gmail)),
            ),
            step(
                "Editing Gmail",
                "Review the existing sign-in. Edit the client or permissions in the same place.",
                dialog("settings", OAuthView::Settings(OAuthExample::Existing)),
            ),
        ]),
        pair(
            "before-after",
            step(
                "Adding Gmail",
                "The project has one Google client. Use client and sign in opens the browser for Gmail.",
                dialog("gmail-ready", OAuthView::GmailReady),
            ),
            step(
                "Returning to Gmail",
                "Both rows keep their actions. Sign in again applies a new choice to Gmail only.",
                dialog("gmail-existing", OAuthView::Settings(OAuthExample::Existing)),
            ),
        ),
        says("Back returns to Add or Edit. Keep both rows in the draft while the server stays the same. Cancel discards the draft. Verify the issuer again if the URL changes."),
    ])
}

fn drive() -> Part {
    section("1   Connect Drive").id("first").of([
        says("The Google examples assume a verified issuer. Drive needs a registered client, so Sign in and OAuth settings open the same screen."),
        pair(
            "drive-flow",
            step(
                "Click OAuth settings…",
                "Either bottom button checks the server first.",
                scene("oauth-add-drive").id("add").cut(404, 86, 512, 375),
            ),
            step(
                "Click Add… in the client row",
                "The project has no matching client. The form opens only when you ask to add one.",
                dialog("drive-start", OAuthView::Settings(OAuthExample::Drive)),
            ),
        ),
        pair(
            "drive-details",
            step(
                "Enter the application details",
                "Name the client for the project. Enter the client ID and any required secret.",
                dialog("drive-empty", OAuthView::Empty(OAuthExample::Drive)),
            ),
            step(
                "Click Done",
                "Return to OAuth settings. The client is still a draft.",
                dialog("drive-filled", OAuthView::Filled(OAuthExample::Drive)),
            ),
        ),
        pair(
            "drive-access",
            step(
                "Choose permissions",
                "Tick a permission and click Done. Cancel leaves the draft as it was.",
                dialog("drive-picker", OAuthView::Permissions(OAuthPermissions::Drive)),
            ),
            step(
                "Review and click Sign in",
                "Approve Drive in the browser. The project saves the Google client when sign-in succeeds.",
                dialog("drive-ready", OAuthView::Entered(OAuthExample::Drive)),
            ),
        ),
    ])
}

fn gmail() -> Part {
    section("2   Add Gmail").id("second").of([
        says("When the project has one client for the exact verified issuer, show it in the client row. Only the final sign-in button confirms reuse."),
        pair(
            "gmail-flow",
            step(
                "Click OAuth settings…",
                "Set up a second server in the same project.",
                scene("oauth-add-gmail").id("add-gmail").cut(404, 86, 512, 375),
            ),
            step(
                "Review the client and permissions",
                "To use the suggested client, choose the permissions and sign in. To change it, click Edit… beside the client.",
                dialog("gmail-offer", OAuthView::Settings(OAuthExample::Gmail)),
            ),
        ),
        pair(
            "another-flow",
            step(
                "Edit the client",
                "Click Enter client details… to supply a different application.",
                dialog("gmail-clients", OAuthView::Clients(OAuthExample::Gmail)),
            ),
            step(
                "Enter a different client ID",
                "Done returns to OAuth settings and keeps your permission choices. The saved secret stays private.",
                dialog("gmail-empty", OAuthView::Empty(OAuthExample::Gmail)),
            ),
        ),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("New details for Gmail").of([dialog("gmail-filled", OAuthView::Filled(OAuthExample::Gmail))]),
            part("Review the new client").of([dialog("gmail-entered", OAuthView::Entered(OAuthExample::Gmail))]),
        ]),
    ])
}

fn calendar() -> Part {
    section("3   Add Calendar").id("third").of([
        says("One registration appears once, however many servers use it. The Google client keeps its identity if Drive is renamed or removed."),
        pair(
            "calendar-flow",
            step(
                "Click Sign in",
                "This service requires a registered client.",
                scene("oauth-add-calendar").id("add-calendar").cut(404, 86, 512, 375),
            ),
            step(
                "Review OAuth settings",
                "Check the name and client ID. Click Choose… beside Calendar permissions.",
                dialog("calendar-settings", OAuthView::Settings(OAuthExample::Calendar)),
            ),
        ),
        pair(
            "calendar-access",
            step(
                "Search for events",
                "Select a permission and click Done. Only Calendar’s list appears here.",
                dialog("calendar-picker", OAuthView::Permissions(OAuthPermissions::Calendar)),
            ),
            step(
                "Click Use client and sign in",
                "Each server keeps its own account, permissions and tokens.",
                dialog("calendar-ready", OAuthView::CalendarReady),
            ),
        ),
        says("If several clients match, choose one by name and ID. The OAuth clients board shows how to choose or add a client."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Enter another client").of([dialog("calendar-empty", OAuthView::Empty(OAuthExample::Calendar))]),
            part("Finish the draft").of([dialog("calendar-filled", OAuthView::Filled(OAuthExample::Calendar))]),
            part("Review the new client").of([dialog("calendar-entered", OAuthView::Entered(OAuthExample::Calendar))]),
        ]),
    ])
}

fn automatic() -> Part {
    section("When Notion accepts Roundhouse").id("automatic").of([
        says("Sign in can go directly to the browser. OAuth settings shows the same two rows with Roundhouse as the client. Its public document URL serves as the client ID."),
        across().gap(Space::XLarge).align(Align::Start).of([
            pair(
                "buttons",
                step(
                    "Add Notion",
                    "Click Sign in to approve access in Notion, or OAuth settings to review the defaults.",
                    scene("oauth-add-notion").id("add-notion").cut(404, 86, 512, 375),
                ),
                step(
                    "Review the defaults",
                    "Click Edit… beside the client to use your own registration.",
                    dialog("notion-settings", OAuthView::Settings(OAuthExample::Notion)),
                ),
            ),
            part("Review the built-in client").of([dialog("notion-clients", OAuthView::Clients(OAuthExample::Notion))]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Enter a client ID").of([dialog("notion-empty", OAuthView::Empty(OAuthExample::Notion))]),
            part("A client without a secret").of([dialog("notion-filled", OAuthView::Filled(OAuthExample::Notion))]),
            part("Review in OAuth settings").of([dialog("notion-entered", OAuthView::Entered(OAuthExample::Notion))]),
        ]),
    ])
}

fn permissions() -> Part {
    section("Choosing permissions").id("permissions").of([
        says("Slack lists 34 permissions. Its initial challenge names none. With several choices and no required scopes, ask for a selection before opening the browser. Done returns to the draft."),
        pair(
            "select-all",
            step(
                "Click Select all",
                "Select all includes every available permission, even write access.",
                dialog("one", OAuthView::Permissions(OAuthPermissions::Drive)),
            ),
            step(
                "Review before clicking Done",
                "Clear all removes optional permissions. A permission required for the current request stays selected.",
                dialog("all", OAuthView::Permissions(OAuthPermissions::DriveAll)),
            ),
        ),
        pair(
            "slack-flow",
            step(
                "Click Sign in",
                "Discovery tells Roundhouse to ask for a registered client.",
                scene("oauth-add-slack").id("add-slack").cut(404, 86, 512, 375),
            ),
            step(
                "Enter a client ID and choose permissions",
                "The example assumes a public desktop client using PKCE. Slack’s metadata lists only clients with a secret.",
                dialog("slack-settings", OAuthView::Settings(OAuthExample::Slack)),
            ),
        ),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Add a Slack client").of([dialog("slack-empty", OAuthView::Empty(OAuthExample::Slack))]),
            part("Complete the details").of([dialog("slack-filled", OAuthView::Filled(OAuthExample::Slack))]),
        ]),
        pair(
            "slack-access",
            step(
                "Search the full list",
                "Two channel permissions are selected. Search for users:read and tick one more.",
                dialog("slack-picker", OAuthView::Permissions(OAuthPermissions::Slack)),
            ),
            step(
                "Check all three permissions",
                "Click Edit… to go back to the list, or Sign in to open the browser.",
                dialog("slack-ready", OAuthView::Entered(OAuthExample::Slack)),
            ),
        ),
        pair(
            "select-results",
            step(
                "Click Select all results",
                "Add both matches, keeping the channel permissions outside the search.",
                dialog("matches", OAuthView::Permissions(OAuthPermissions::Slack)),
            ),
            step(
                "Check the total",
                "Clear results removes the two matches. The channel permissions stay selected.",
                dialog("selected-results", OAuthView::Permissions(OAuthPermissions::SlackResults)),
            ),
        ),
        says("Show the exact scope. Add a description only where the meaning is known for this service. Keep required scopes visible even if they’re missing from the list."),
        across().id("other-scopes").gap(Space::XXLarge).align(Align::Start).of([
            part("The server requires a scope for this request").of([dialog("required", OAuthView::Permissions(OAuthPermissions::Required))]),
            part("Add a scope the server didn’t list").of([dialog("custom", OAuthView::Permissions(OAuthPermissions::Custom))]),
        ]),
    ])
}

fn editing() -> Part {
    section("Manage a shared client").id("managing").of([
        says("Edit the client in its own row. Replace secret is a separate action on that client. Show how many other servers use it. If the set changes, ask for confirmation again."),
        pair(
            "edit-flow",
            step("Edit Gmail", "Click OAuth settings…", scene("oauth-edit-gmail").id("edit").cut(404, 86, 512, 375)),
            step(
                "Review OAuth settings",
                "Click Edit… beside Google OAuth client.",
                dialog("edit-settings", OAuthView::Settings(OAuthExample::Existing)),
            ),
        ),
        pair(
            "rotation",
            step(
                "Manage this client",
                "Enter client details… switches Gmail alone. Replace secret… affects both servers.",
                dialog("existing-clients", OAuthView::Clients(OAuthExample::Existing)),
            ),
            step("Confirm a replacement", "No other server’s permissions change.", dialog("replace", OAuthView::Replace)),
        ),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Change client for Gmail alone").of([dialog("existing-entered", OAuthView::Entered(OAuthExample::Existing))]),
            part("Calendar joins while you’re replacing the secret").of([dialog("joined", OAuthView::Joined)]),
        ]),
        says("Switching clients or removing a server leaves the others alone. The project keeps the client for reuse until someone removes it in OAuth clients."),
    ])
}

fn retrying() -> Part {
    section("Try again").id("recovery").of([
        says("Check the issuer before asking for credentials or offering a saved client. Keep the draft after a failed attempt. Use the exact redirect URI the person registered, even if another port is free. Leave an existing sign-in alone until a new one succeeds."),
        says("When the issuer check fails, explain it in the form that started the check. If the port is busy, keep the client and permissions visible above the explanation. If the service rejects the client after approval, show the reason in the server row. Review settings restores the draft."),
        part("Keep setup in place during the check").of([frame("checking", client_ui::on_boards::mcp_catalog(client_ui::on_boards::CatalogView::Checking, look::shown_dialog))]),
        across().id("errors").gap(Space::XXLarge).align(Align::Start).of([
            part("The service names a different issuer").of([dialog("mismatch", OAuthView::Unverified)]),
            part("The registered port is busy").of([dialog("busy", OAuthView::Busy)]),
            part("The service refuses the client").of([frame("refused", client_ui::on_boards::sign_in_problem(client_ui::on_boards::McpIssue::RejectedClient))]),
        ]),
    ])
}

pub fn mcp_oauth() -> Board {
    board("Bring an OAuth client to an MCP server").status(Status::Ready).of([
        says("In Settings, choose the project and open MCP servers. Drive, Gmail and Calendar can use the same Google client even when the accounts and permissions differ."),
        section("Where sign-in starts").id("start").of([
            says("Add server opens this dialog. Leave Key and None alone. Services that accept automatic registration can still go straight to the browser."),
            scene("oauth-add-drive").id("project"),
        ]),
        overview(),
        drive(),
        gmail(),
        calendar(),
        permissions(),
        automatic(),
        editing(),
        retrying(),
        section("Back in the project").id("return").of([
            says("Use the existing progress row while the browser is open. Cancellation leaves the saved servers as they were."),
            scene("settings-mcp-waiting").id("waiting").cut(511, 32, 809, 288),
            says("If the provider rejects the shared credentials during renewal, show Can’t renew access on each server whose renewal failed. Keep the grant and retry."),
            scene("oauth-cant-renew").id("renewal").cut(511, 32, 809, 424),
        ]),
    ])
}
