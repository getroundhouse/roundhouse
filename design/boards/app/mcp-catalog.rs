// Open apps/desktop/src/tool_sign_in/approved.html in a browser to see the return page.
use board::prelude::*;
use client_ui::on_boards::{CatalogName, CatalogView, McpIssue, McpSignIn, OAuthExample, OAuthPermissions, OAuthView};

fn catalog(id: &'static str, view: CatalogView) -> Part {
    frame(id, client_ui::on_boards::mcp_catalog(view, look::shown_dialog))
}

fn oauth(id: &'static str, view: OAuthView) -> Part {
    frame(id, client_ui::on_boards::mcp_oauth(view, look::shown_dialog))
}

fn browse() -> Part {
    section("Search or paste a URL").id("browse").of([
        says("Open Add server in a project’s MCP servers settings. The field has focus. Two columns keep all twelve services visible. Nothing is selected until you click a service."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Browse the catalog").of([catalog("unified", CatalogView::SearchOrPaste(""))]),
            part("Click Google Drive").of([catalog("connect", CatalogView::Drive)]),
        ]),
        says("Back restores the search. Add another server by starting again. Only Sign in or OAuth settings starts discovery."),
    ])
}

fn search() -> Part {
    section("Find the same service either way").id("search").of([
        says("Filter the catalog by name or host. Pasting an exact catalog URL shows the same service. Keep the field editable until you click the result."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Search by name").of([catalog("match", CatalogView::SearchOrPaste("drive"))]),
            part("Paste the catalog URL").of([catalog("exact", CatalogView::SearchOrPaste("https://drivemcp.googleapis.com/mcp/v1"))]),
        ]),
        says("Edit opens the full form for a different name, URL or authentication method. Editing an existing server skips the catalog."),
    ])
}

fn names() -> Part {
    section("A second account").id("names").of([
        says("If this project already has Gmail, open the form with the first free name, starting at Gmail 2. Keep the suggestion editable. Once the person types a name, leave it alone."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Choose Gmail again").of([catalog("suggested", CatalogView::Name(CatalogName::SecondAccount))]),
            part("Delete the number").of([catalog("duplicate", CatalogView::Name(CatalogName::Duplicate))]),
        ]),
        says("Check the name agents use. If two names look different but mean the same thing to an agent, explain what to change. Clear the correction as soon as the name works."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Design_Docs already exists").of([catalog("normalized", CatalogView::Name(CatalogName::SameForAgents))]),
            part("Only the city at the end differs").of([catalog("prefix", CatalogView::Name(CatalogName::SamePrefix))]),
        ]),
    ])
}

fn address() -> Part {
    section("Use a custom address").id("address-entry").of([
        says("Keep the entire address. A different path or query can change the tools the server offers, even on a familiar host."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("A private server").of([catalog("pasted", CatalogView::SearchOrPaste("https://mcp.northwind.example/mcp"))]),
            part("A different path on GitHub’s server").of([catalog("custom-path", CatalogView::SearchOrPaste("https://api.githubcopilot.com/mcp/readonly"))]),
        ]),
        says("For a valid custom URL, show the name and authentication fields immediately. Keep the existing checks and the warning about keys in URLs. Clear the address to browse again."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("A name outside the catalog").of([catalog("missing", CatalogView::SearchOrPaste("runbooks"))]),
            part("Correct an incomplete address").of([catalog("invalid", CatalogView::SearchOrPaste("https://"))]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Edit the details of Drive").of([scene("oauth-add-drive").id("drive").cut(404, 86, 512, 375)]),
            part("Name a custom server and choose Key").of([scene("settings-mcp-key").id("manual").cut(404, 86, 512, 488)]),
        ]),
    ])
}

fn automatic() -> Part {
    section("Go straight to the browser").id("automatic").of([
        says("Sign in opens the browser when the service accepts Roundhouse’s public client or lets Roundhouse register automatically. Check this with the service for both catalog entries and pasted URLs."),
        part("Sign in to Artificial Analysis").of([catalog("analysis", CatalogView::Analysis)]),
        says("For a new connection, select all permissions listed by the MCP server and include anything else it requires. If it names none, use the service’s defaults. Apply this to registered clients too."),
        says("Artificial Analysis lists four permissions and requires none up front. Sign in requests all four. Open OAuth settings first to choose fewer or use a different client."),
    ])
}

fn review() -> Part {
    section("Control access").id("access").of([
        says("OAuth settings shows what Sign in would request. Required permissions stay selected. An optional permission can include write access or prevent sign-in if an administrator blocks it."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Open OAuth settings explicitly").of([oauth("defaults", OAuthView::Settings(OAuthExample::Analysis))]),
            part("Edit permissions to keep just one").of([oauth("limited", OAuthView::Permissions(OAuthPermissions::Analysis))]),
        ]),
        says("Keep the person’s choices when they go back. Signing in again keeps a narrower grant and adds required permissions. Never fill an intentionally cleared selection. A change of issuer or a failed check stops sign-in."),
    ])
}

fn consent() -> Part {
    section("Sign in to Drive").id("consent").of([
        says("For a client you register, Sign in still opens OAuth settings. Drive needs that step. A saved client also needs your confirmation."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Add the client with all three permissions selected").of([oauth("review", OAuthView::DriveSetup)]),
            part("Explain the name before Google asks").of([oauth("branding", OAuthView::GoogleBranding)]),
        ]),
        says("Show this hint when the verified issuer is Google. Office is a label in this project. Google takes the name on its consent screen from the Google Cloud project that owns the client ID."),
    ])
}

fn retry() -> Part {
    section("Return to setup without losing your choices").id("retry").of([
        says("Choose Waiting for approval in the server row to reopen the same request. Back to setup in the row menu ends the attempt and restores the draft."),
        says("After the browser request starts, keep a failure on its row. Never reopen setup automatically. Sign-in timed out starts a fresh request with the same choices. Back to setup restores them without the error."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Approval expires on a new server").of([frame("expired-add", client_ui::on_boards::sign_in_rows(McpSignIn::ExpiredDraft, 746))]),
            part("Back to setup").of([oauth("restored", OAuthView::Entered(OAuthExample::Drive))]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The saved connection still works").of([frame("edit-failed", client_ui::on_boards::sign_in_rows(McpSignIn::StillConnected, 746))]),
            part("Discard only the changes").of([frame("expired-edit", client_ui::on_boards::sign_in_problem(McpIssue::ExpiredEdit))]),
        ]),
        says("If the service rejects a set of permissions, open the picker with the original choices. The error doesn’t identify a particular permission to remove."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The request needs a change").of([
                frame("review-draft", client_ui::on_boards::sign_in_rows(McpSignIn::Rejected, 746)),
                frame("invalid-scopes", client_ui::on_boards::sign_in_problem(McpIssue::Permissions)),
            ]),
            part("Review all three choices").of([oauth("chosen", OAuthView::Permissions(OAuthPermissions::DriveAll))]),
            part("Keep read access").of([oauth("reduce", OAuthView::Permissions(OAuthPermissions::Drive))]),
        ]),
        says("Done returns to OAuth settings. Sign in starts a fresh attempt with the edited selection. If all permissions are required, direct the person to check the registered app or contact the administrator."),
        says("For a service’s own error, show the service name and its exact error code. Only show short identifiers. Keep descriptions and redirect URLs private because they can contain credentials."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The service refused access").of([frame("failed-draft", client_ui::on_boards::sign_in_rows(McpSignIn::Denied, 746))]),
            part("Google returns its own error code").of([frame("provider-error", client_ui::on_boards::sign_in_problem(McpIssue::Provider))]),
            part("The access_denied code leaves the cause open").of([frame("denied", client_ui::on_boards::sign_in_problem(McpIssue::Denied))]),
        ]),
        says("If the service reports an error without a usable code, say that sign-in failed."),
        says("Leave a working connection alone until sign-in succeeds. A partial grant is a successful sign-in. Keep the permissions the service granted and let the person request more later."),
    ])
}

pub fn mcp_catalog() -> Board {
    board("Find and connect an MCP server").status(Status::Ready).of([
        says("Find one MCP server by name or URL, then choose how to connect it to your project."),
        browse(),
        search(),
        names(),
        address(),
        automatic(),
        review(),
        consent(),
        retry(),
        section("Return from the browser").id("return").of([
            says("The browser can acknowledge the approval as soon as it reaches Roundhouse. The hub still needs to exchange the code. Only the app can confirm that the server connected."),
            says("The page says “Approval received” and tells you to close the tab and return to the app. It loads no outside resources and shows nothing from the redirect. A refusal, a late reply or a mismatched sign-in must never show this page."),
            part("Check for Signed in beside Drive").of([scene("oauth-project").id("connected").cut(520, 40, 790, 215)]),
        ]),
    ])
}
