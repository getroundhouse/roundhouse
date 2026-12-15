// Point an agent to another workspace without leaving the chat.
use board::prelude::*;
use client_ui::on_boards::WorkspaceView;

fn copying() -> Part {
    section("Copy and paste").id("flow").of([
        says("You’re writing in one workspace. You want its agent to look at another one, even in a different project on this hub."),
        across().id("handoff").fill(Color::pane()).pad(Space::XLarge).gap(Space::XXLarge).align(Align::Start).of([
            part("1   Right-click a workspace").width(314).of([
                screen("workspace-link-menu").id("menu").cut(0, 248, 314, 254),
                says("Choose Copy link on Fix the login redirect. Your chat stays open."),
            ]),
            part("2   Paste into the open chat").width(604).of([
                screen("workspace-link-draft").id("chip"),
                says("The chip goes where you paste. A typed address stays editable until you finish the word. The agent gets the full link."),
                says("The other workspace receives no message. Renaming it changes the title on the chip and leaves the link intact."),
            ]),
        ]),
    ])
}

fn title() -> Part {
    section("From the open workspace").id("title").of([
        says("Rest the pointer on the workspace title to open the card. Name and Path keep their own copy buttons."),
        across().id("card").gap(Space::XXLarge).align(Align::Start).of([
            part("Short ID and Copy link").width(380).of([
                frame("with-id", client_ui::on_boards::workspace_popover(WorkspaceView::Station)),
                says("Show the first and last eight characters of the ID. Copy link stays on the right of the last row."),
            ]),
            part("Hover over Copy link").width(380).of([
                frame("hover", client_ui::on_boards::workspace_link_hover(look::shown_tooltip)),
                says("Hover to see the full ID. Click to copy roundhouse://workspace/ followed by that ID."),
            ]),
        ]),
    ])
}

fn details() -> Part {
    section("Checking the destination").id("details").of([
        says("The link names one workspace on this hub. An archived workspace still has a record. A missing one can’t open here."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("When the chip wraps").width(604).of([
                screen("workspace-link-wrapped").id("wrapped"),
                says("The whole chip moves to the next line. Its title shares a baseline with the words beside it. Backspace removes the chip in one go."),
            ]),
            part("A link this hub can’t find").width(604).of([
                screen("workspace-link-missing").id("missing"),
                says("Keep the address intact. Show a broken link so you can replace it. Leave a bare ID or malformed link as ordinary text."),
            ]),
        ]),
        part("In the composer and after sending").width(920).of([
            says("Projects, workspaces, chats and proposals use the same chips in the composer and the sent prompt as in this reply. Click a chip after sending to open its destination."),
            screen("roundhouse-links-composer").id("composer"),
            screen("roundhouse-links").id("reply"),
        ]),
    ])
}

pub fn workspace_links() -> Board {
    board("Workspace links").status(Status::Ready).of([
        says("Give an agent the exact workspace to look at, even when two workspaces have the same title."),
        copying(),
        title(),
        details(),
        section("In the window").id("window").of([
            says("Copy from a different row without switching to it. The open chat is where you paste."),
            screen("titles-in-the-sidebar").window().ring(9, 414, 270, 34).ring(307, 695, 564, 148),
        ]),
    ])
}
