// Projects: a project that holds one repository or several, as `docs/guide/concepts/projects.md` says. This board
// holds what the dialog that adds a project has to do, where a project shows in the app today, the pieces the design
// system lacks, the flow that adds a project, and each other place a project of several repositories shows: making a
// workspace, where a workspace says its repository, and the project's settings.

use board::prelude::*;

// One thing the dialog has to do, and how to tell that it does.
fn test(does: &str, told_by: &str) -> Part {
    stack()
        .gap(Space::XSmall)
        .of([text(does).typeset(Type::Body).ink(Color::text()), text(told_by).width(860).typeset(Type::Body).ink(Color::text_muted())])
}

// One place in the app the feature changes: its name, what changes there, and the gallery's window of it as it is.
fn place(id: &str, name: &str, changes: &str, window: Part) -> Part {
    stack().id(id).gap(Space::Medium).of([
        text(name).typeset(Type::PageTitle).ink(Color::text()),
        text(changes).width(1280).typeset(Type::Body).ink(Color::text_muted()),
        window,
    ])
}

// One step of a flow: what the person did to get here, and the dialog as the build draws it.
fn step(id: &str, did: &str, shows: &str, dialog: Part) -> Part {
    stack().id(id).gap(Space::Medium).of([
        text(did).typeset(Type::Heading).ink(Color::text()),
        text(shows).width(472).typeset(Type::Body).ink(Color::text_muted()),
        dialog,
    ])
}

// A piece under its name and what it's for.
fn piece(name: &str, what: &str, shown: Part) -> Part {
    stack().gap(Space::Medium).width(448).of([
        text(name).typeset(Type::Heading).ink(Color::text()),
        text(what).width(448).typeset(Type::Body).ink(Color::text_muted()),
        shown,
    ])
}

// The list a project is made from: its search, what's ticked first, and the places another repository comes from.
fn picking_well() -> Part {
    frame(
        "well",
        look::on_boards::well([
            look::on_boards::search_row("Search your repositories on GitHub"),
            look::on_boards::well_rule(),
            look::on_boards::well_rows([
                look::on_boards::row_of(look::on_boards::Slot::Box(true), look::on_boards::owned_by("northwind"), "northwind/signals", true),
                look::on_boards::row_of(look::on_boards::Slot::Box(false), look::on_boards::owned_by("ada"), "ada/badges", false),
                look::on_boards::row_of(look::on_boards::Slot::Box(false), look::on_boards::owned_by("railway-club"), "railway-club/timetable", false),
            ]),
            look::on_boards::well_rule(),
            look::on_boards::well_rows([
                look::on_boards::doing_row(Lucide::FolderOpen, "From a folder…", ""),
                look::on_boards::doing_row(Lucide::FolderPlus, "New repository…", ""),
            ]),
        ]),
    )
}

// Each way a row of that list stands.
fn rows() -> Part {
    frame(
        "rows",
        look::on_boards::well([look::on_boards::well_rows([
            look::on_boards::row_of(look::on_boards::Slot::Box(true), look::on_boards::Pictured::Made, "field-notes", false),
            look::on_boards::row_of(look::on_boards::Slot::Box(true), look::on_boards::Pictured::Folder, "dotfiles", false),
            look::on_boards::row_of(look::on_boards::Slot::Box(true), look::on_boards::owned_by("northwind"), "northwind/signals", true),
            look::on_boards::row_of(look::on_boards::Slot::Box(false), look::on_boards::owned_by("ada"), "ada/badges", false),
            look::on_boards::row_of(look::on_boards::Slot::Working, look::on_boards::owned_by("northwind"), "northwind/ledger", true),
            look::on_boards::row_of(look::on_boards::Slot::Done, look::on_boards::owned_by("railway-club"), "railway-club/timetable", true),
            look::on_boards::row_failed(look::on_boards::Pictured::Made, "ada_northwind/android", "ada_northwind already has a repository called android.", true),
            look::on_boards::row_warned(
                look::on_boards::Pictured::Folder,
                "scratchpad",
                "This repository isn't on GitHub, so only workspaces that run directly on this Mac can use it.",
            ),
            look::on_boards::row_of(look::on_boards::Slot::In, look::on_boards::owned_by("ada"), "ada/notes", true),
            look::on_boards::row_of(look::on_boards::Slot::BoxThenCross, look::on_boards::Pictured::Folder, "field-guide", false),
        ])]),
    )
}

pub fn projects() -> Board {
    board("Projects").status(Status::ReadyForReview).of([
        says("A project holds one repository or several. This board designs the dialog that adds one, and each other place a project of several repositories shows: making a workspace, where a workspace says its repository, and the project's settings."),
        decided(
            "2026-12-11, #1614",
            "Adding a repository by its address goes. A repository on another git host is added by its folder on the hub's computer, where that computer's git login reaches it.",
        )
        .name("Adding by address"),
        decided(
            "2026-12-11, #1614",
            "A clone Roundhouse keeps is said to be managed by Roundhouse, where the choice said its data folder and a project's list its clone. The owner found on trying it that managed alone doesn't say the clone isn't somewhere the person opens, and suggested saying internally. The line under the list says Roundhouse manages its clones internally, which he called better, and the menu says Managed by Roundhouse.",
        )
        .name("What Roundhouse's own clone is called"),
        decided(
            "2026-12-11, #1614",
            "When one of several repositories can't be cloned or made, the dialog stays open and its row says why. The button tries again for what's left, and the project appears once every repository is in.",
        )
        .name("When one of several fails"),
        decided(
            "2026-12-11, #1614",
            "A repository's row shows its owner's picture from GitHub. The app fetches nothing from GitHub today, so the hub has to hand each owner's picture over, and how isn't designed.",
        )
        .name("A picture on each repository"),
        decided(
            "2026-12-11, #1614",
            "A row in the project shows GitHub's mark at its end when its repository is linked to GitHub. Its picture doesn't have to say so.",
        )
        .name("Linked to GitHub"),
        decided(
            "2026-12-11, #1614",
            "A row that couldn't be brought in keeps its height, and a mark at its end says why in the row's tooltip. A line under the box says what stops the project being added: one failure in full, and several as a count, with nothing more said.",
        )
        .name("How a failure is said"),
        decided(
            "2026-12-11, #1614",
            "A folder or a new repository isn't in GitHub's list, so unticked it has nowhere to go back to. Its row has a ticked box as every row in the project has, which is a cross while the pointer is over the row. Only a click on the cross takes it out, and a click anywhere else on the row does nothing: in the trial a click anywhere did, and the owner took a row out by accident.",
        )
        .name("Taking out a row that isn't from GitHub"),
        decided("2026-12-11, #1614", "Unticking a row that failed and pressing Add project adds the project without it.").name("Going on without a repository that failed"),
        decided(
            "2026-12-11, #1614",
            "A folder that's already a clone of a GitHub repository looks the same as a repository Roundhouse will clone, with its owner's picture and GitHub's mark. A row doesn't say who can see a repository, or that it's private.",
        )
        .name("What a row doesn't tell apart"),
        decided(
            "2026-12-11, #1614",
            "One choice under the box says where everything Roundhouse clones or makes goes: Roundhouse manages them, or each gets a folder inside one the person chooses. So the step for a new repository asks for no folder, and says where it will be, which the owner asked for on trying it. The one exception is a new repository that isn't on GitHub while Roundhouse manages them: it's the only copy, so it says the folder it's made in. A folder added where it is stays there. The choice shows from the start, so it's there before the first repository is added, and its line says too when the project holds a folder added where it is. The owner found it uneven, on trying the dialog, that clones had one choice and a new repository another. He saw the words of the line under the box as they are now, and asked for nothing more.",
        )
        .name("Where what Roundhouse clones or makes goes"),
        decided(
            "2026-12-12, #1614",
            "Where a repository can run follows from two things: whether it's linked to GitHub, and whether the provider's workers share the hub's filesystem. A worker that shares it uses the repository's folder when it has one, and otherwise a clone Roundhouse manages there. A worker that doesn't always uses its own clone, so it runs only what's linked. A folder added with a remote that resolves is linked as it's added, as today. Linking one later comes later, in a project's settings, and the limit stands until then.",
        )
        .name("Where a repository can run"),
        decided(
            "2026-12-12, #1614",
            "A clone Roundhouse manages is made on each machine when a workspace there first needs it, as today. Only a clone into a folder the person chose is made as the project is added.",
        )
        .name("When a clone is made"),
        decided(
            "2026-12-12, #1614",
            "The choice of a folder is the hub's, kept by the hub and the same from every client. It's offered on any hub's machine, so on another machine's hub too once the app can choose a folder there (#3625).",
        )
        .name("Whose the choice of a folder is"),
        decided(
            "2026-12-11, #1614",
            "Cancel, once some repositories are in and one has failed, closes the dialog, adds no project and deletes nothing. The add checks everything it can before it clones or makes anything.",
        )
        .name("Cancel after a failure"),
        decided(
            "2026-12-11, #3627",
            "A new repository is on GitHub unless the person chooses Not on GitHub. The files of a folder that's made a repository are left as they are, untracked.",
        )
        .name("A new repository"),
        decided(
            "2026-12-12, #1614",
            "A repository that isn't linked to GitHub has a warning mark on its row, on a hub with a provider that doesn't share the hub's filesystem. Its tooltip says: This repository isn't on GitHub, so only workspaces that run directly on this Mac can use it. The step for a new repository that isn't on GitHub says the same. The line under the box says nothing of providers. It says Roundhouse manages its clones internally, or Roundhouse puts its clones in the folder chosen, after Folders you added stay where they are when any were.",
        )
        .name("What the dialog says of providers"),
        decided(
            "2026-12-12, #1614",
            "Taking a repository out of its project, and removing a project, are left out of this design and are #3745. Nothing removes either today.",
        )
        .name("Removing"),
        decided(
            "2026-12-12, #1614",
            "A workspace's top bar names its repository before its branch, whether its project holds one repository or several.",
        )
        .name("Where a workspace says its repository"),
        across().gap(Space::XXLarge).align(Align::Start).of([
            section("What the dialog has to do").id("tests").of([
                says("The flow below is judged against these."),
                stack().gap(Space::Large).of([
                    test(
                        "1 · A project of one repository from GitHub takes no more steps than today.",
                        "Today it's three presses: Add project, the repository, Add.",
                    ),
                    test(
                        "2 · It doesn't ask for everything at once.",
                        "Count the kinds of thing on screen as it opens and once one repository is added. A person can say what the dialog wants from them without reading all of it.",
                    ),
                    test(
                        "3 · What the project will hold is in sight before it's added.",
                        "Every repository chosen is listed, wherever it came from, and a search doesn't hide one.",
                    ),
                    test(
                        "4 · The part that adds a repository is the part a project's settings use to add another later.",
                        "It stands without the name field.",
                    ),
                    test("5 · It works on another machine's hub.", "There the app can't choose a folder, so only GitHub is offered."),
                    test(
                        "6 · Every state the dialog has today still has a place.",
                        "No account, reading, nothing matches, GitHub couldn't be read, and the hub refused.",
                    ),
                ]),
            ]),
            section("Where a project is today").id("today").of([
                says("Four places, each in its whole window as this checkout draws it, with the part that changes ringed."),
                grid(2).gap(Space::XXLarge).of([
                    place(
                        "sidebar",
                        "1 · The sidebar and the top bar",
                        "The sidebar lists each project by its name, with its workspaces under it. The top bar names the workspace and its branch. A workspace in a multi-repo project says which repository it's in.",
                        screen("project-collapsed").window().ring(8, 222, 272, 195).ring(300, 8, 330, 24),
                    ),
                    place(
                        "add",
                        "2 · Add project",
                        "The dialog adds one repository, picked from GitHub or given by its address, or a folder. The project takes the repository's name.",
                        screen("add-project").window().ring(405, 86, 510, 588),
                    ),
                    place(
                        "new",
                        "3 · New workspace",
                        "The dialog asks which project the workspace is in. In a multi-repo project it also asks which of its repositories.",
                        screen("new-workspace-projects").window().ring(306, 94, 152, 106),
                    ),
                    place(
                        "settings",
                        "4 · Settings",
                        "Every page is the hub's or the person's. No page is a project's, so nothing lists a project's repositories, renames it or removes it.",
                        screen("settings-mcp-none").window().ring(8, 83, 272, 342),
                    ),
                ]),
            ]),
            section("Pieces the design system lacks").id("pieces").of([
                says("The flow below is built from these, with a label over the list and a quiet line under it. Each would be a component of the design system, and none is one yet."),
                across().gap(Space::XXLarge).of([
                    piece(
                        "A checkbox",
                        "Ticks a row into the project, and says whether a new repository is also made on GitHub.",
                        across()
                            .gap(Space::Large)
                            .of([frame("unchecked", look::on_boards::checkbox(false)), frame("checked", look::on_boards::checkbox(true))]),
                    ),
                    piece(
                        "A row of the project's list",
                        "Its box, a picture, its name and GitHub's mark when it's linked to GitHub. A green folder is what Roundhouse makes, a plain one a folder used where it is, and an owner's picture a repository on GitHub. Once the project is being added the box is a spinner, then a tick. A row that couldn't be brought in gets its box back and a mark at its end, and says why in its tooltip. One that isn't on GitHub, where that limits it, has a quieter mark where GitHub's would be. One the project holds already has a tick and no box. The last has a box that's a cross under the pointer, for a row that can only be taken out.",
                        rows(),
                    ),
                    piece(
                        "A list set into the dialog",
                        "One edge holds the search, the rows, and under a rule the places another repository comes from, so they read as one thing. The search has no box round it.",
                        picking_well(),
                    ),
                    piece(
                        "A choice of one from a few, under its label",
                        "Whose account a new repository is made under on GitHub, and who can see it. The sidebar's hub switcher is a choice like this, drawn there by hand. A dialog has had none, so a choice in one has been a button with a menu.",
                        frame("captioned", look::on_boards::captioned("Owner", look::on_boards::select("owner", Lucide::Github, "ada_northwind"), "")),
                    ),
                ]),
            ]),
        ]),
        section("Adding a project").id("flow").of([
            says("The owner chose these four on 2026-12-11 to go on with, tried them in the app that day in a build of this checkout, and said it looked pretty good. The dialog is the name and one box, which holds the search, every repository ticked or offered, and the two other places one comes from. Nothing is cloned or made until the project is added."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "open",
                    "1 · Add project",
                    "GitHub's list is open, since that's where most repositories come from. The line under the box says where clones go before anything is added, which the owner asked for on 2026-12-11, so someone who starts with a new repository has seen the choice.",
                    screen("add-project").id("open-dialog").built("s-open").cut(425, 78, 472, 590),
                ),
                step(
                    "one",
                    "2 · A repository ticked",
                    "It moves to the top as it's ticked. GitHub's mark says it's linked, and the name's field shows the name the project takes. Add project is the third press, as today.",
                    screen("add-project").id("one-dialog").built("s-one").cut(425, 78, 472, 590),
                ),
                step(
                    "all",
                    "Every kind of row",
                    "What Roundhouse makes is first, with a green folder: a new repository, and folders that aren't in git yet. Then folders used where they are, then what's cloned, then the rest of GitHub's list.",
                    screen("add-project").id("all-dialog").built("s-all").cut(425, 78, 472, 740),
                ),
                step(
                    "over",
                    "Pointer over a row",
                    "Its end says where it is on the computer: a folder's path, or that Roundhouse manages the clone. What says this to the keyboard isn't designed.",
                    screen("add-project-point-folder").id("over-dialog").built("s-all").cut(425, 78, 472, 740),
                ),
            ]),
            says("The rest of the flow in that layout. The owner saw these on 2026-12-11 and found the long list, the search, where clones go, another machine's hub and the states with no rows good. What he asked to change is under them."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "new-repository",
                    "New repository…",
                    "The one place that's a step, without labels as the main view is, which the owner chose on 2026-12-11. It's made when the project is added, so its button puts a row in the list. It asks for no folder, since it goes where the one choice under the box says, and a line says where that is. Its menus are below.",
                    screen("add-project-settled-new").id("new-repository-dialog").built("s-new-owner").cut(425, 78, 472, 290),
                ),
                step(
                    "where",
                    "Where they go",
                    "One choice for everything Roundhouse clones or makes: it manages them, or each gets a folder inside the one chosen. The owner asked on 2026-12-11 that the menu say nothing more of either, and suggested a rule between what Roundhouse manages and the person's folders, which he found good as drawn.",
                    screen("add-project-clones").id("where-dialog").built("s-one").cut(425, 78, 715, 640),
                ),
                step(
                    "where-folder",
                    "With a folder chosen",
                    "New repositories go in it too, on GitHub or not. The line first said what it clones or makes, and the owner asked what or makes was for, so it says clones alone: the step for a new repository says where one that isn't on GitHub is made.",
                    screen("add-project-clones").id("where-folder-dialog").built("s-rows-folder").cut(425, 78, 715, 760),
                ),
            ]),
            says("A folder added where it is comes first in the line, since Roundhouse manages nothing of it, and the choice is last, beside the gear that changes it. The owner asked for this on 2026-12-11. He found the first words drawn unclear: These are in their own folders didn't say which, and Clones are managed by Roundhouse didn't say which clones in a project that held none. So the clones are Roundhouse's in every line. One folder was named and several were called the folders you added, and on 2026-12-12 he asked for one sentence for both, Folders you added stay where they are, since each row says where its folder is under the pointer. The copy Roundhouse makes is called a clone throughout, not a checkout: he asked which was right, and went on with clone."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "only-folder",
                    "Only a folder",
                    "The line says folders you added stay where they are, and the choice is still there for what's added next.",
                    screen("add-project").id("only-folder-dialog").built("s-own-only").cut(425, 78, 472, 650),
                ),
                step(
                    "only-folders",
                    "Only folders",
                    "More than one say the same. The second is a folder that's a clone of a GitHub repository already, so at rest its row looks like one Roundhouse would clone, and the line is what says it isn't.",
                    screen("add-project").id("only-folders-dialog").built("s-own-two").cut(425, 78, 472, 680),
                ),
            ]),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "long",
                    "A long list",
                    "The box holds eight and a half rows and then scrolls. The search above and the two places below stay in sight.",
                    screen("add-project").id("long-dialog").built("s-long").cut(425, 78, 472, 740),
                ),
                step(
                    "end",
                    "Its end, with more coming",
                    "",
                    screen("add-project-settled-end").id("end-dialog").built("s-end").cut(425, 78, 472, 740),
                ),
                step(
                    "end-failed",
                    "The rest couldn't be read",
                    "Today this is a banner over the dialog.",
                    screen("add-project-settled-end").id("end-failed-dialog").built("s-end-failed").cut(425, 78, 472, 740),
                ),
            ]),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "search",
                    "Searching",
                    "What's ticked stays, whatever is searched.",
                    screen("add-project-settled-search").id("search-dialog").built("s-search").cut(425, 78, 472, 590),
                ),
                step(
                    "no-match",
                    "Nothing matches",
                    "",
                    screen("add-project-settled-no-match").id("no-match-dialog").built("s-search").cut(425, 78, 472, 600),
                ),
                step(
                    "working",
                    "Add project pressed",
                    "Each row's box is a spinner while it's made, or cloned into a folder that was chosen, then a tick. What can't fail goes first and what's made goes last. A repository whose clone Roundhouse manages is only written down, so it's in at once: the owner decided on 2026-12-12 that each machine makes that clone when a workspace there first needs it, as today.",
                    screen("add-project").id("working-dialog").built("s-working").cut(425, 78, 472, 740),
                ),
            ]),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "remote",
                    "On another machine's hub",
                    "The app can't choose a folder on the hub's machine until #3625, so GitHub's list is the one place drawn, and the hub manages each clone. That's a limit for now and not a rule: the owner decided on 2026-12-11 that a folder is offered on any hub's machine. Whether a new repository is offered there is open on #3627.",
                    screen("add-project-settled-point-remote").id("remote-dialog").built("s-remote").cut(425, 78, 472, 505),
                ),
                step(
                    "from-settings",
                    "From a project's settings",
                    "The same box without the name manages the repositories of a project there already, which the owner chose on 2026-12-11 for now, as the easiest path. The ones it holds have a tick and no box, and ticking another adds it. Taking one out isn't designed here: nothing removes a repository today, and on 2026-12-12 he put that off to #3745, which gives them their boxes.",
                    screen("add-project").id("from-settings-dialog").built("s-add").cut(425, 78, 472, 550),
                ),
            ]),
            says("What takes the place of GitHub's rows when there are none to show. What's ticked and the other two places stay as they are."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "no-account",
                    "No GitHub account",
                    "",
                    screen("add-project-no-account").id("no-account-dialog").built("s-open").cut(425, 78, 472, 405),
                ),
                step(
                    "reading",
                    "Reading",
                    "",
                    screen("add-project-settled-reading").id("reading-dialog").built("s-open").cut(425, 78, 472, 445),
                ),
                step(
                    "unread",
                    "GitHub couldn't be read",
                    "",
                    screen("add-project-unread").id("unread-dialog").built("s-open").cut(425, 78, 472, 460),
                ),
            ]),
            says("The step for a new repository, with the owner before the name as GitHub's form for a new repository has it, which the owner chose on 2026-12-11. He asked that who can see it be a separate choice, since an organisation in an enterprise has Internal beside Public and Private, and found these good the same day. Whether it's on GitHub unless said otherwise is open on #3627."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "github-owner",
                    "The owner's menu",
                    "The accounts and organisations a repository can be made under, and the choice not to put it on GitHub.",
                    screen("add-project-settled-new-owner").id("github-owner-dialog").built("s-new-owner").cut(425, 78, 472, 290),
                ),
                step(
                    "github-visibility",
                    "Who can see it",
                    "Internal is offered only where GitHub offers it.",
                    screen("add-project-settled-new-visibility").id("github-visibility-dialog").built("s-new-org").cut(425, 78, 472, 290),
                ),
                step(
                    "github-local",
                    "Not on GitHub",
                    "The slash and the choice of who can see it go. It's the only copy, so while Roundhouse manages clones it says its own folder.",
                    screen("add-project-settled-new").id("github-local-dialog").built("s-new-local").cut(425, 78, 472, 250),
                ),
                step(
                    "github-local-first",
                    "Not on GitHub, the first time",
                    "It starts at the folder chosen last. Before any was chosen there's nowhere to start, so the line asks, and Add repository waits for the answer. The owner decided on 2026-12-12 that it asks, and that the gear chooses the folder as it changes it every time after: he chose that over a button beside the line, the main button, and a separate control for the folder. He asked for the words to say parent, since the repository gets a folder inside the one chosen, and called the words as drawn fine.",
                    screen("add-project-settled-new").id("github-local-first-dialog").built("s-new-local-first").cut(425, 78, 472, 250),
                ),
                step(
                    "github-local-folder",
                    "Not on GitHub, with a folder chosen for everything",
                    "It goes in that folder as the rest do, so it asks nothing and says where.",
                    screen("add-project-settled-new").id("github-local-folder-dialog").built("s-new-local-folder").cut(425, 78, 472, 240),
                ),
                step(
                    "github-folder",
                    "On GitHub, with a folder chosen for everything",
                    "",
                    screen("add-project-settled-new").id("github-folder-dialog").built("s-new-owner-folder").cut(425, 78, 472, 290),
                ),
            ]),
            says("A row that couldn't be brought in, as the owner decided on 2026-12-11. Each row's mark says why in its tooltip, and the line under the box says one failure in full and counts several."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "failed",
                    "One failed",
                    "The line is in place of where clones go, beside the button that tries again. Nothing above it moves.",
                    screen("add-project").id("failed-dialog").built("s-failed-line").cut(425, 78, 472, 725),
                ),
                step(
                    "failed-two",
                    "Two failed",
                    "",
                    screen("add-project").id("failed-two-dialog").built("s-failed-two").cut(425, 78, 472, 725),
                ),
                step(
                    "failed-why",
                    "The pointer over one of them",
                    "",
                    screen("add-project-settled-why-clone").id("failed-why-dialog").built("s-failed-two").cut(425, 78, 715, 725),
                ),
            ]),
            says("Taking out a row that isn't in GitHub's list, a folder or a new repository, as the owner decided on 2026-12-11. The pointer is over dotfiles."),
            grid(4).gap(Space::XXLarge).of([step(
                "out-box",
                "A ticked box, a cross under the pointer",
                "At rest every row in the project looks the same.",
                screen("add-project-point-folder").id("out-box-dialog").built("s-rows-box").cut(425, 78, 472, 740),
            )]),
            says("Changing a new repository before the project is added, which the owner raised on 2026-12-11. Nothing is made yet, so its row can open its step again. He saw this the same day and found it good."),
            grid(4).gap(Space::XXLarge).of([
                step(
                    "change-row",
                    "The pointer over a new repository",
                    "A pencil shows beside its place, which is where the one choice under the box puts it.",
                    screen("add-project-settled-point-made").id("change-row-dialog").built("s-rows-follows").cut(425, 78, 472, 740),
                ),
                step(
                    "change-step",
                    "The pencil opens its step again",
                    "",
                    screen("add-project-settled-new").id("change-step-dialog").built("s-new-edit").cut(425, 78, 472, 290),
                ),
            ]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            section("Where workspaces run").id("providers").of([
                says("What's decided is at the top of the board: where a repository can run, when a clone is made, and whose the choice of a folder is. These steps draw what the dialog says of it on a hub with a provider besides its own machine. On a hub with only its own machine nothing here shows, and the dialog is as above."),
                says("The owner proposed the warning on the row on 2026-12-12, so the line under the box says nothing of providers, and chose its words the same day. The mark sits where GitHub's would be, and the row's tooltip says why. The words name no provider and no kind of provider: they say what can use the repository, which is a workspace that runs directly on the hub's machine. A sandbox on that machine doesn't, and neither does another machine, so directly is the word that draws the line. This Mac stands for the hub's machine as Settings names it. The Providers page says the other side, since a provider can be set up after a project: that a provider clones each repository, and which ones it can't run. That's the providers work's to design, as #3747."),
                grid(4).gap(Space::XXLarge).of([
                    step(
                        "unlinked",
                        "A folder that isn't on GitHub",
                        "Its row has a warning mark at its end. The line under the box says nothing of it.",
                        screen("add-project").id("unlinked-dialog").built("s-both-unlinked").cut(425, 78, 472, 640),
                    ),
                    step(
                        "unlinked-why",
                        "The pointer over its row",
                        "The tooltip says what it can't do, as a row that failed says why.",
                        screen("add-project-settled-why-unlinked").id("unlinked-why-dialog").built("s-both-unlinked").cut(425, 78, 715, 640),
                    ),
                    step(
                        "both-new-local",
                        "A new repository, not on GitHub",
                        "Its step says the same as the row will, before there's a row to say it.",
                        screen("add-project-settled-new").id("both-new-local-dialog").built("s-new-local-both").cut(425, 78, 472, 250),
                    ),
                ]),
            ]),
            section("A project of several repositories, in the rest of the app").id("several").of([
                says("Northwind holds three repositories and signal-box one. Each place is its whole window. A project of one repository asks nothing more than it does today, and says one thing more: its top bar names the repository too."),
                grid(2).gap(Space::XXLarge).of([
                    place(
                        "several-new",
                        "Making a workspace",
                        "Beside the project is the repository the workspace works in, which opens a menu of the project's repositories. It starts on the one chosen last. A project of one repository has no second choice.",
                        screen("new-workspace-repository").built("p-multi").window().ring(411, 89, 156, 146),
                    ),
                    place(
                        "several-says",
                        "Where a workspace says its repository",
                        "The top bar names the repository before the branch, in every project, one of a single repository too: the owner said on 2026-12-12 that it's good to know which repository a workspace is in, beside its branch. The sidebar's rows don't, since a row is named for its task and the project already groups them.",
                        screen("conversation").built("p-multi").window().ring(386, 6, 304, 28),
                    ),
                    place(
                        "several-settings",
                        "A project's settings",
                        "Settings lists each project under the person's own pages, which the owner called a fine start on 2026-12-11. On 2026-12-12 he kept the page to a project's name and its repositories, so other work adds what else a project has, such as its MCP servers (#3527). Manage repositories opens the box that adds them. Each row says where its repository is kept, which he called fine for now. A row has no menu yet: he wants one, with taking the repository out as its quick way, and it comes with removing (#3745).",
                        screen("settings-project").built("p-multi").window(),
                    ),
                    place(
                        "one-settings",
                        "The settings of a project of one repository",
                        "The same page, with one row under Repositories.",
                        screen("settings-project-one").built("p-multi").window(),
                    ),
                ]),
            ]),
            section("On an iPhone").id("phone").of([
                says("Today, as the gallery draws it. The owner said on 2026-12-12 that the iPhone app leaves managing projects out for now, so it adds no project and has no page for one. It makes a workspace by choosing a project from a list. A project of several repositories would list them under its name, so it's still one tap. A board can't draw a build of the iPhone app yet, so that isn't shown here."),
                across().gap(Space::XXLarge).of([screen("phone/new-workspace"), screen("phone/workspaces")]),
            ]),
        ]),
    ])
}
