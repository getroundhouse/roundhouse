// An open MCP call always has two headings. Both parts of a result belong under Output.
use board::prelude::*;

pub fn mcp_tool_output() -> Board {
    board("MCP tool output").status(Status::Ready).of([
        says("Keep Input and Output in place. Highlight each JSON value separately and preserve the fields the tool sent."),
        section("Matching JSON").id("matching").of([
            says("When the text repeats the structured value, show it once. Show original keeps the spacing the tool sent. Show formatted returns to the indented view."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("When the call opens").of([screen("tool-mcp-matching")]),
                part("After Show original").of([screen("tool-mcp-original")]),
            ]),
        ]),
        section("When the two differ").id("different").of([
            says("Keep the text visible and indent Structured data below it. Start with both in view. Find opens the data to show a match, and copying includes only the parts in view."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("When the call opens").of([screen("tool-mcp-different")]),
                part("After collapsing Structured data").of([screen("tool-mcp-folded")]),
            ]),
        ]),
        section("One field").id("one").of([
            says("With only text or only structured data, keep the plain Output heading. Check each text block separately for JSON."),
            screen("tool-repeated-open"),
        ]),
        section("On a phone").id("phone").of([across()
            .align(Align::Start)
            .gap(Space::XXLarge)
            .of([screen("phone/tool-mcp-matching"), screen("phone/tool-mcp-different")])]),
    ])
}
