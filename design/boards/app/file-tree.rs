// How files and folders are laid out in the sidebar's All files and Changes trees.
use board::prelude::*;

fn trees() -> Part {
    section("The two trees").id("trees").of([
        says("Both tabs share one tree of folders and files: folders come first, and a folder holding only another folder shares its row. Changes starts with every folder open; All files starts with them closed."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Changes · in folders").of([
                says("Folders lead with a small chevron and a large muted folder icon, Space::Small (8px) apart. Each level indents 18px so a nested chevron's stroke lines up under its parent's folder icon. Files have no leading icon and reserve the chevron's slot (20px) so they line up with folders at the same depth and stay clear of sibling guides.").width(432),
                scene("changes-tree").id("changes-tree"),
            ]),
            part("All files").of([
                says("Every row leads with one large (16px) icon and Space::Small (8px) gap, with no chevrons. Each level indents 24px so child icons sit directly under parent names, and vertical guides run down the centre of each folder icon.").width(432),
                scene("all-files").id("all-files"),
            ]),
        ]),
    ])
}

fn changes_list() -> Part {
    section("Changes as a list").id("list").of([
        says("In Changes' flat list, there are no folders or chevrons, so paths start flush at the row's padding with muted folder prefixes before each file name."),
        scene("changes").id("changes-list"),
    ])
}

pub fn file_tree() -> Board {
    board("File tree").status(Status::Ready).of([
        says("How folders, files and vertical guides align in the right sidebar's All files and Changes tabs."),
        trees(),
        changes_list(),
    ])
}
