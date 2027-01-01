// What a right-click offers on everything the app draws as a thing it knows.
use board::prelude::*;
use client_ui::on_boards::RightClicked;
use client_ui::{FileIs, FilePlace};

fn menu(id: &str, on: RightClicked) -> Part {
    frame(id, client_ui::on_boards::right_click_menu(on, look::shown_menu))
}

fn images() -> Part {
    section("Images").id("images").of([
        says("Copy image puts a PNG on the clipboard whatever the image was, so it pastes anywhere. Save image as… keeps the original file, and saves a diagram, which has none, as the same PNG. The same menu opens on the image in the chat and once it’s enlarged."),
        across().id("image-menus").align(Align::Start).gap(Space::XXLarge).of([
            part("In a reply").width(640).of([scene("reply-image").id("reply").cut(0, 0, 640, 460)]),
            stack().gap(Space::XLarge).of([
                part("From a file in the worktree").width(260).of([
                    says("Open file shows the file as it is now. The chat keeps the copy the agent sent."),
                    menu("reply-image", RightClicked::ReplyImage),
                ]),
                part("Pasted, or from a tool").width(260).of([menu("loose-image", RightClicked::LooseImage)]),
            ]),
            stack().gap(Space::XLarge).of([
                part("A diagram").width(260).of([menu("diagram", RightClicked::Diagram)]),
                part("Attached to a draft").width(260).of([menu("attached", RightClicked::AttachedImage)]),
            ]),
        ]),
    ])
}

fn chips() -> Part {
    section("Chips, links and text").id("chips").of([
        says("The first row does what a click does. Copying comes next. An issue’s and a pull request’s chip keep the menu they have."),
        across().id("chip-menus").align(Align::Start).gap(Space::XXLarge).of([
            part("A file").width(260).of([
                across().of([frame("file-chip", look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs").lines(12, Some(40)))]),
                menu("file-chip-menu", RightClicked::File(FilePlace::Chip, FileIs::File)),
            ]),
            part("A folder").width(260).of([
                across().of([frame("folder-chip", look::chip(ChipKind::Folder, ChipSize::Regular, "crates/protocol/"))]),
                menu("folder-chip-menu", RightClicked::File(FilePlace::Chip, FileIs::Folder)),
            ]),
            part("A workspace, chat, proposal or project").width(260).of([
                across().of([frame(
                    "chat-chip",
                    look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Layout review").doing(Signal::Idle, Work::NoPr),
                )]),
                menu("chat-chip-menu", RightClicked::RoundhouseChip),
            ]),
            part("A site, or a link in a reply").width(260).of([
                across().of([frame("site-chip", look::chip(ChipKind::Site, ChipSize::Regular, "docs.rs"))]),
                menu("link-menu", RightClicked::WebLink),
            ]),
            part("Text in a chat").width(260).of([
                says("With something selected."),
                menu("selected-menu", RightClicked::SelectedText),
                says("With nothing selected, in a reply."),
                menu("reply-menu", RightClicked::ReplyText),
            ]),
        ]),
        says("A subagent’s and an MCP server’s chip get no menu. Each would hold one row that repeats the click, or none."),
    ])
}

fn files() -> Part {
    section("Files and folders in the right sidebar").id("files").of([
        says("Copy path gives the path in the worktree, as the file bar’s button does. Copy full path starts at the disk’s root. Windows says Show in File Explorer and Linux Show in file manager."),
        across().id("file-menus").align(Align::Start).gap(Space::XXLarge).of([
            part("All files").width(432).of([scene("all-files").id("all-files").cut(0, 80, 432, 400)]),
            part("A file").width(260).of([menu("file-row", RightClicked::File(FilePlace::AllFiles, FileIs::File))]),
            part("A folder").width(260).of([menu("folder-row", RightClicked::File(FilePlace::AllFiles, FileIs::Folder))]),
            part("A file in Changes").width(260).of([menu("changed-row", RightClicked::File(FilePlace::Changed, FileIs::File))]),
        ]),
        says("Add to prompt writes the path where the caret was in the composer and leaves the keys there. A menu leaves out what can’t work, rather than showing it off."),
        across().id("shorter-menus").align(Align::Start).gap(Space::XXLarge).of([
            part("A deleted file in Changes")
                .width(260)
                .of([menu("deleted-row", RightClicked::File(FilePlace::Changed, FileIs::Deleted))]),
            part("A file outside the worktree")
                .width(260)
                .of([menu("outside-chip", RightClicked::File(FilePlace::Chip, FileIs::Outside))]),
            part("On another machine")
                .width(260)
                .of([says("This computer’s file manager and apps can’t reach its files."), menu("elsewhere", RightClicked::FileElsewhere)]),
        ]),
    ])
}

fn others() -> Part {
    section("Tabs and headings").id("others").of([
        says("A workspace on Home gets the menu it has in the sidebar, until it’s archived."),
        across().id("other-menus").align(Align::Start).gap(Space::XXLarge).of([
            part("The file tab").width(260).of([menu("file-tab", RightClicked::File(FilePlace::Tab, FileIs::File))]),
            part("A chat’s tab").width(260).of([menu("chat-tab", RightClicked::ChatTab)]),
            part("A project’s heading").width(260).of([menu("project", RightClicked::ProjectHeading)]),
            part("An archived workspace on Home").width(260).of([menu("archived", RightClicked::ArchivedWorkspace)]),
        ]),
    ])
}

pub fn right_click_menus() -> Board {
    board("Right-click menus").status(Status::Ready).of([
        says("Right-click anything Roundhouse draws as a thing it knows, and find what you’d do with it."),
        images(),
        chips(),
        files(),
        others(),
    ])
}
