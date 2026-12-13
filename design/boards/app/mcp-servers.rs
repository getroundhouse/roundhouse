// The card that opens above the plug in the desktop composer.
use board::prelude::*;

pub fn mcp_servers() -> Board {
    board("A chat’s MCP servers").status(Status::Ready).of([
        says("Hover over the plug or Tab to it to see which servers this chat can use."),
        section("One card, three views").id("flow").of([
            says("Click a row with an arrow or press Enter to open it. Back returns to the same place. Press Escape or click outside to close the card."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Choose a server").width(300).of([
                    screen("mcp-servers").id("servers").cut(431, 16, 300, 321),
                    says("Built-in servers come first, then the servers added in Roundhouse, then the agent’s own servers. Omit empty groups."),
                ]),
                part("Scan the tools").width(300).of([
                    screen("mcp-tools").id("tools").cut(16, 16, 300, 449),
                    says("Show the exact tool names in alphabetical order, each with one line of its description when available. Keep the heading in view as the list scrolls."),
                ]),
                part("Inspect a tool").width(300).of([
                    screen("mcp-tool").id("details").cut(16, 16, 300, 322),
                    says("Read what handle_dialog does without running it. Show the name, type and purpose of each input, and whether it’s required."),
                ]),
            ]),
        ]),
        section("Recognizing a server").id("icons").of([
            says("Use the server’s own icon whenever it supplies one, including servers from the CLI. Prefer the closest size for this display and a dark variant when available."),
            says("Otherwise use the built-in mark or a logo for the address saved in Roundhouse. A name alone gets a plug. Renaming “Design files” keeps the Figma logo."),
            says("Center each mark in a 16-point column. The browser’s address bar, the computer’s pointer and the Roundhouse fan share a copper accent. The fan sits one point lower to line up with the lowercase name."),
        ]),
        section("When information is missing").id("availability").of([
            says("A count alone has no arrow. A tool name alone takes one line and has no arrow. A server can still offer sign-in or reload from its row."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Names only").of([screen("mcp-tool-names").id("names").cut(16, 16, 300, 153)]),
                part("Sign in").of([screen("mcp-servers-sign-in").id("sign-in").cut(431, 16, 300, 318)]),
                part("Reload").of([screen("mcp-servers-reload").id("reload").cut(431, 16, 300, 318)]),
            ]),
        ]),
    ])
}
