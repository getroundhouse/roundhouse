use board::prelude::*;

fn sidebar() -> Part {
    section("The open workspace and a button on another row").id("sidebar").of([
        says("The workspace alder stays open while the pointer moves over aspen. Clicking Archive acts on aspen without opening it. The brighter title on cedar means it needs attention."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Open on alder").of([scene("list-alder").cut(0, 212, 290, 372)]),
            part("Point at aspen").of([scene("row-end").cut(0, 212, 290, 372)]),
            part("Point at Archive").of([scene("list-archive").cut(0, 212, 290, 372)]),
            part("Collapse the project").of([scene("list-fold-project").cut(0, 212, 290, 372)]),
        ]),
        part("On Home, search filters the rows and Archive stays visible").of([scene("home-search").cut(0, 0, 1030, 105)]),
    ])
}

fn tree() -> Part {
    section("Folders expand in place").id("tree").of([
        says("Indentation and guides show which folder contains each file. Highlight the whole row. In Changes the parent folders distinguish the two files named sidebar.rs."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Open model.rs").of([scene("list-file").cut(0, 40, 432, 548)]),
            part("Point at client.rs").of([scene("list-file-hover").cut(0, 40, 432, 548)]),
            part("Collapse src").of([scene("list-folder-closed").cut(0, 40, 432, 548)]),
            part("Review the diff for model.rs").of([scene("list-change").cut(0, 40, 432, 548)]),
        ]),
        part("The file stays open when its row is hidden").of([scene("list-folder-closed").window().id("editor")]),
    ])
}

fn palette() -> Part {
    section("The command that Enter will run").id("palette").of([
        says("The arrow keys skip headings. The highlight moves with the footer action. The text matches stay in place."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("New chat").of([scene("palette-commands").window().cut(224, 70, 872, 326)]),
            part("Down to New terminal").of([scene("list-second-command").window().cut(224, 70, 872, 326)]),
            part("Down across the heading").of([scene("list-next-group").window().cut(224, 70, 872, 326)]),
        ]),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Open a workspace").of([scene("palette-workspaces").window().cut(224, 70, 872, 560)]),
            part("Up to Search transcripts").of([scene("list-search-action").window().cut(224, 70, 872, 560)]),
        ]),
    ])
}

fn result(name: &'static str, id: &'static str) -> Part {
    part(name).of([scene(id).window().cut(132, 70, 1056, 608)])
}

fn search() -> Part {
    section("The workspace and the match inside it").id("search").of([
        says("Read across to see the next match in the same workspace. Read down to change workspaces. A click previews the exchange. Enter opens the message."),
        grid(2).gap(Space::XLarge).of([
            result("First workspace, first match", "transcript-groups"),
            result("First workspace, second match", "list-next-match"),
            result("Second workspace, first match", "list-next-workspace"),
            result("Second workspace, second match", "list-next-workspace-match"),
        ]),
    ])
}

fn narrow() -> Part {
    section("The same query in a narrow window").id("narrow").of([
        says("In the palette, workspace rows grow together while commands stay short. In transcript search the preview replaces the results. Back brings the list back to the same workspace."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Workspaces and commands").of([scene("palette-compact").window().cut(0, 70, 480, 720)]),
            part("Transcript results by workspace").of([scene("transcript-results").window().cut(0, 70, 480, 514)]),
            part("Preview the first result").of([scene("transcript-preview").window().cut(0, 70, 480, 514)]),
        ]),
    ])
}

pub fn lists_in_use() -> Board {
    board("Lists outside Settings").status(Status::Exploring).of([
        says("Current desktop behavior. Compare what stays highlighted, what the pointer changes and what happens when you act."),
        decided(
            "2026-12-20",
            "Keep the current fills. Using the text colour at 6% for hover and 9% for selection keeps the selected row distinct while the pointer moves over another row.",
        )
        .name("Row hover and selection"),
        sidebar(),
        tree(),
        palette(),
        search(),
        narrow(),
    ])
}
