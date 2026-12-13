// The card that opens above the plug in the desktop composer.
use board::prelude::*;

fn card(id: &str, name: &str, height: u16) -> Part {
    screen(name).id(id).cut(16, 16, 300, height)
}

pub fn mcp_servers() -> Board {
    board("A chat’s MCP servers").status(Status::Ready).of([
        says("Hover over the plug or Tab to it to see which servers the chat can use, inspect their tools and manage connections."),
        section("One card, three views").id("flow").of([
            says("A chevron opens the next view. Click the row or press Enter. Back returns to the same place. Press Escape or click outside to close the card."),
            across().id("inspect").gap(Space::XXLarge).align(Align::Start).of([
                part("Choose a server").width(300).of([
                    screen("mcp-servers").id("servers").cut(431, 16, 300, 321),
                    says("Built-in servers come first, then the servers added in Roundhouse, then the agent’s own servers. Omit empty groups."),
                ]),
                part("Scan the tools").width(300).of([
                    screen("mcp-tools").id("tools").cut(16, 16, 300, 449),
                    says("List the exact tool names alphabetically, each with one line of its description when available. Keep the heading in view as the list scrolls."),
                ]),
                part("Inspect a tool").width(300).of([
                    screen("mcp-tool").id("details").cut(16, 16, 300, 322),
                    says("Read what handle_dialog does without running it. Show the name, type and purpose of each input and whether it’s required."),
                ]),
            ]),
        ]),
        section("Recognizing a server").id("icons").of([
            says("Use the server’s own icon whenever it supplies one, including servers from the CLI. Prefer the closest size for this display and a dark variant when available."),
            says("Otherwise use the built-in mark or a logo for the address saved in Roundhouse. A name alone gets a plug. Renaming “Design files” keeps the Figma logo."),
            says("Center each mark in a 16-point column. The browser’s address bar, the computer’s pointer and the Roundhouse fan share a copper accent. The fan sits one point lower to line up with the lowercase name."),
        ]),
        section("Connecting a server").id("retry").of([
            says("The right arrow means connect sooner. The circular arrow means try again. Both have the tooltip “Connect now”. Only the chevron opens the tool list."),
            across().id("connect").gap(Space::XXLarge).align(Align::Start).of([
                part("1 · Waiting and failed").width(300).of([
                    card("before", "mcp-servers-waiting", 349),
                    says("Figma will connect when Codex is idle. Notion couldn’t connect. Press the circular arrow beside Notion."),
                ]),
                part("2 · Connecting").width(300).of([
                    card("trying", "mcp-servers-connecting", 349),
                    says("A spinner replaces Notion’s arrow. Codex keeps working. Figma is still waiting."),
                ]),
                part("3 · Tools available").width(300).of([
                    card("connected", "mcp-servers-connected", 349),
                    says("The tool count and chevron return. If the connection fails again, restore the circular arrow and show the reason under the name when known."),
                ]),
            ]),
        ]),
        section("Before stopping work").id("waiting").of([
            says("Codex picks up a new server when the turn and any background commands finish. Connecting sooner requires a restart."),
            says("If restarting would interrupt work, explain what will stop. Choose “Keep working” to let the server connect automatically later."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("During a turn").of([screen("reload-question-working").id("confirm").cut(436, 86, 448, 172)]),
                part("With background commands").of([screen("restart-question-background").id("background").cut(436, 86, 448, 172)]),
            ]),
        ]),
        section("Several failed connections").id("grouped").of([
            says("Codex tries every failed server together. Show progress on each affected row, whichever circular arrow you press."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("1 · Two failures").width(300).of([card("failed", "mcp-servers-failed", 349)]),
                part("2 · Press either arrow").width(300).of([card("both-trying", "mcp-servers-retrying", 349)]),
                part("3 · Both connected").width(300).of([card("both-ready", "mcp-servers-retried", 349)]),
            ]),
        ]),
        section("Editing a connected server").id("scope").of([
            says("Claude Code can reload one server. Keep the current tools available while a saved change waits for the turn to finish."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("A saved change").width(300).of([
                    card("deferred", "mcp-servers-deferred", 349),
                    says("Show when the change will take effect. The chevron still opens Figma’s tools."),
                ]),
                part("Apply the change now").width(300).of([
                    card("now", "mcp-tools-deferred", 278),
                    says("Reload applies the change immediately. It can interrupt a call to this server."),
                ]),
            ]),
        ]),
        section("Reloading tools").id("manual").of([
            says("When the agent can reload a working server, put Reload beside its tools. The server list keeps its tool count until the reload begins."),
            across().id("refresh").gap(Space::XXLarge).align(Align::Start).of([
                part("1 · Open the server")
                    .width(300)
                    .of([card("ready", "mcp-tools-reload", 278), says("Use Reload to check for changes to the tools on a working server.")]),
                part("2 · Reloading").width(300).of([
                    card("reloading", "mcp-tools-reloading", 116),
                    says("Replace the old list while the agent reconnects. Keep Back available."),
                ]),
                part("3 · Connected").width(300).of([
                    card("next-turn", "mcp-tools-next-turn", 142),
                    says("Stop the spinner when Claude Code connects. Explain when the list will arrive, then show it as soon as it’s available."),
                ]),
            ]),
        ]),
        section("Signing in").id("recovery").of([
            says("Closing the card leaves the sign-in running. The card and Settings share the same attempt."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Opening the page").width(300).of([
                    screen("mcp-servers-starting-sign-in").id("starting-sign-in").cut(431, 16, 300, 126),
                    says("Offer Cancel as soon as sign-in starts. There’s no link until the browser has a page to open."),
                ]),
                part("Waiting for approval").width(300).of([
                    screen("mcp-servers-signing-in").id("pending").cut(431, 16, 300, 126),
                    says("While the page is waiting for approval, the link opens it again. Its tooltip says “Open sign-in page again”."),
                ]),
                part("After Cancel").width(300).of([
                    screen("mcp-servers-sign-in").id("cancelled").cut(431, 16, 300, 126),
                    says("Cancel ends the attempt and keeps the card open. Choose Sign in on the same row to start again."),
                ]),
            ]),
        ]),
        section("When information is missing").id("availability").of([
            says("Only show a chevron when there’s a view to open. Sign in stays on the server row."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Names only").width(300).of([
                    screen("mcp-tool-names").id("names").cut(16, 16, 300, 153),
                    says("A tool with no details takes one line and has no chevron."),
                ]),
                part("Sign-in and tool count").width(300).of([
                    screen("mcp-servers-sign-in").id("sign-in").cut(431, 16, 300, 126),
                    says("Sign in to Linear from its row. Notion has a tool count but no list to open."),
                ]),
                part("Reload without a tool list").width(300).of([
                    screen("mcp-servers-reload").id("reload").cut(431, 16, 300, 126),
                    says("If the agent supports Reload and there’s no list to open, show the shortcut on hover or keyboard focus."),
                ]),
            ]),
        ]),
    ])
}
