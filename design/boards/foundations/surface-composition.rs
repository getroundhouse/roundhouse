// A surface can share a background with its container, sit beside a pane or float across both.
use board::prelude::*;

fn layers() -> Part {
    section("Which surfaces belong together?").id("relationships").of([
        says("Each sample has a matching screen below. Read 1 to 3 from the outside in. In 4 to 6, compare the menu with the surface it covers."),
        frame("layers", look::on_boards::surface_layers()),
    ])
}

fn contained() -> Part {
    section("Inside a surface").id("contained").of([
        says("Compare resting backgrounds after any tint. Share the surrounding fill when spacing or a line is enough. Give a distinct inner surface a lighter fill. Reserve the lightest greys for small pieces."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("1 · Add project").width(496).of([
                says("The name field and repository picker sit directly on the dialog. Search shares the picker’s fill. A line separates it from the results."),
                screen("add-project").id("project").cut(412, 64, 496, 696),
            ]),
            part("2 · Connect an account").width(764).of([
                says("The form shares the page background. Only the command and fields have their own fills. The action ends at the right edge of the fields."),
                screen("settings-agents-connecting").built("audit-a").id("form").cut(556, 178, 764, 500),
            ]),
            part("3 · Update ready").width(290).of([
                says("The update sits two grey steps above the sidebar, just as a small status sits two above Settings. Its button stands out in copper."),
                screen("update-ready").built("update-relative").id("update-panel").cut(0, 606, 290, 254),
            ]),
        ]),
    ])
}

fn floating() -> Part {
    section("Floating over the work").id("floating").of([
        says("The same Help menu works over the sidebar and the lighter update card. Keep its fill, edge and shadow steady. The view below each open menu shows what it covers."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("4 · Help over the sidebar").width(290).of([
                stack()
                    .height(100)
                    .of([says("Open Help at the foot of the sidebar. The menu is a little lighter than the area behind it.")]),
                screen("help-menu").id("help").cut(0, 560, 290, 300),
                screen("sidebar-on-home").id("sidebar").cut(0, 560, 290, 300),
            ]),
            part("5 · Menu over a pull request").width(432).of([
                stack().height(100).of([says(
                    "Hover over a pull request in chat and open its menu. The fills match. The edge and shadow show where the menu covers the text.",
                )]),
                screen("reference-card-menu").id("overlap").cut(0, 90, 432, 300),
                screen("reference-card-pull-request").id("hover").cut(0, 90, 432, 300),
            ]),
            part("6 · Help over Update ready").width(290).of([
                stack().height(100).of([says(
                    "Open Help with an update waiting. The menu and card share a grey. The menu’s edge and shadow show where it covers Restart to update.",
                )]),
                screen("help-over-update").built("update-relative").id("over-panel").cut(0, 560, 290, 300),
                screen("update-ready").built("update-relative").id("panel").cut(0, 560, 290, 300),
            ]),
        ]),
    ])
}

fn anchors() -> Part {
    section("Where a popup opens").id("anchors").of([
        says("Keep one fill, edge and shadow across the backgrounds a popup can cover. The control that opens it can be somewhere else."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("An anchor outside the popup").width(320).of([
                says("The info icon opens Update details. The update card sits in the sidebar. The details float above it, with a gap between the two. Neither one sets the other’s colour."),
                screen("update-details").built("update-relative").id("update").cut(0, 496, 290, 364),
            ]),
            part("A menu across three backgrounds").width(464).of([
                says("The model menu opens from the composer and crosses the pane and a code block. It keeps one background along its entire length."),
                screen("model-picker").id("menu").cut(0, 0, 464, 420),
            ]),
            part("On a phone").width(402).of([
                says("A menu can cover much of the screen. Keep the same quiet fill as it grows."),
                screen("phone/model-menu").id("touch"),
            ]),
        ]),
    ])
}

fn beside() -> Part {
    section("One divider between panes").id("beside").of([
        says("Draw one thin line where independent panes meet, even when their fills differ. Neither pane sits on top of the other."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The main pane and sidebar").of([
                says("The file tree meets two rows of controls. The divider shows where those rows end and where to drag to resize the sidebar."),
                screen("all-files").window().id("workspace"),
            ]),
            part("Transcript search").of([
                says("The preview can be darker than the results beside it. The same divider separates these panes even though the split is fixed."),
                screen("transcript-search").window().id("palette"),
            ]),
        ]),
    ])
}

fn alignment() -> Part {
    section("Group with alignment and space").id("alignment").of([
        says("When a divider and aligned headings show which controls belong together, let the group share the page. Keep the fill and edge on the controls that need them."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Machine providers").of([
                says("The list and details share the page. The details start XXLarge from the divider."),
                screen("settings-provider-connection").window().id("providers"),
            ]),
            part("Connect an account").of([
                says("Use the same gap. Align the headings and keep actions within the field width."),
                screen("settings-agents-connecting").built("audit-a").window().id("aligned"),
            ]),
        ]),
    ])
}

fn panel_edges() -> Part {
    section("A softer border around a panel").id("panels").of([
        says("When a stationary panel has its own fill and space around it, blend edge at XStrong over the panel fill. Keep the usual line width. The corners still show where the group ends."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("In the sidebar").width(290).of([
                stack()
                    .height(100)
                    .of([says("The border is softer than the divider above both the build note and the restart prompt.")]),
                screen("checkout-note").built("update-panel").id("checkout").cut(0, 650, 290, 210),
                screen("restart-to-update-question").built("update-relative").id("restart").cut(0, 596, 290, 264),
            ]),
            part("Under a popup").width(290).of([
                stack().height(100).of([says("Only the panel below has a softer border. The popup keeps its usual edge and shadow.")]),
                screen("update-details").built("update-relative").id("details").cut(0, 460, 290, 400),
            ]),
            part("Several answers together").width(388).of([
                stack()
                    .height(100)
                    .of([says("The choices and the written answer share one border style. The buttons keep their own outlines.")]),
                screen("proposal-writing").built("audit-a").window().id("answers").cut(500, 187, 388, 456),
            ]),
        ]),
    ])
}

fn edges() -> Part {
    section("Where the border does more").id("edges").of([
        says("The softer panel border leaves the edges of controls and the lines inside a group unchanged."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Repository picker").width(464).of([
                says("One control edge encloses the search field and its results. A quieter line separates them."),
                screen("add-project").id("picker-control").cut(428, 88, 464, 392),
            ]),
            part("Command and output").width(880).of([
                says("The outer edge and the divider inside the block use the same colour. They show which output goes with the command."),
                screen("tool-commands").id("command-edge").cut(0, 52, 880, 192),
            ]),
        ]),
    ])
}

pub fn surface_composition() -> Board {
    board("Surface composition").status(Status::Ready).of([
        says("A group can share its background. A distinct surface inside it uses a lighter fill. Neighbouring panes share a divider. A popup keeps its own fill, edge and shadow wherever it opens."),
        layers(),
        contained(),
        alignment(),
        floating(),
        anchors(),
        beside(),
        panel_edges(),
        edges(),
    ])
}
