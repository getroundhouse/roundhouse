// How a link and a diff comment point to several lines of code.
use board::prelude::*;

pub fn line_ranges() -> Board {
    board("Line ranges").status(Status::Ready).of([
        says("A link points out a block in a file. A comment asks about a block in a diff. Both leave the text free to select and copy."),
        section("Follow a link").id("links").of([
            says("Open src/model.rs:23-27. The first line sits near the top. Scrolling keeps the mark. Escape, a click in the code or a caret move clears it."),
            across().id("highlight").align(Align::Start).gap(Space::XXLarge).of([
                part("Follow the link").of([scene("range-link").id("link")]),
                part("Select the same code for copying").of([scene("range-selection").id("selection")]),
            ]),
        ]),
        section("Pick the lines").id("pick").of([
            says("Click + for one line. Drag up or down for a block. One + stays where you started. A second follows the pointer, meeting the first when you drag back. The buttons and the copper line between them cover the diff signs, so the code stays put. A fold stops the drag. Escape cancels the drag."),
            across().id("gesture").align(Align::Start).gap(Space::XXLarge).of([
                part("Point at line 23").of([scene("range-hover").cut(0, 0, 598, 428).id("hover")]),
                part("Drag through line 27").of([scene("range-drag").cut(0, 0, 598, 428).id("drag")]),
            ]),
        ]),
        section("Write and save").id("write").of([
            says("Release to open one comment below the last line, even after dragging up. Enter saves the comment and clears the bar. Edit brings it back."),
            across().id("comment").align(Align::Start).gap(Space::XXLarge).of([
                part("Writing").of([scene("range-draft").cut(0, 0, 598, 588).id("draft")]),
                part("Saved").of([scene("range-saved").cut(0, 0, 598, 588).id("saved")]),
            ]),
        ]),
        section("Comment on a replacement").id("replacement").of([
            says("In one column, drag across removed and added lines in either direction. One comment shows the old line numbers for removals and the new ones for additions."),
            across().id("mixed").align(Align::Start).gap(Space::XXLarge).of([
                part("Drag up from added 27 to removed 23").of([scene("range-across").cut(0, 0, 598, 428).id("across")]),
                part("One comment below the replacement").of([scene("range-replacement").cut(0, 0, 598, 588).id("both")]),
            ]),
        ]),
        section("Side by side").id("sides").of([
            says("A drag stays in the column where it began, even when a line wraps. The label identifies removed lines."),
            part("Writing on the new version").of([scene("range-split").cut(0, 0, 898, 616).id("new")]),
            part("Editing on the old version").of([scene("range-removed").cut(0, 0, 898, 616).id("old")]),
        ]),
        section("Give it to the agent").id("agent").of([
            says("Add to chat includes the file and the selected lines. A replacement names both ranges and identifies the removed lines."),
            scene("range-chat").id("chat"),
        ]),
    ])
}
