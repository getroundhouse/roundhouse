use board::prelude::*;
use client_ui::on_boards::{CatalogView, DirectoryCase as Case, DirectoryView as View, LoginSet, ProviderSet};

fn overview() -> Part {
    section("Start with the task").id("overview").of([
        says("Try two items someone could confuse. What tells them apart? What should happen when someone picks one? What should still be visible when they move on?"),
        stack().of([
            explained(
                "Combine arrangements",
                "A table can also be a selection list. Transcript search puts a selection list inside a dialog, with a preview beside it.",
            )
            .id("arrangements")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                part("Table").width(442).of([says("Align repeated facts for comparison across items.")]),
                part("Selection list").width(442).of([says("Let people switch the item shown in a detail pane.")]),
                part("Contained list")
                    .width(442)
                    .of([says("Group items within a larger task, such as picking a service while adding a server.")]),
            ])]),
            explained("Name the row action", "An embedded button can be the only target or a second action. Give it separate feedback.")
                .id("interactions")
                .of([across().align(Align::Start).gap(Space::XXLarge).of([
                    part("Open or preview").width(320).of([says("Show an item beside the list or go to another level.")]),
                    part("Expand or collapse").width(320).of([says("Reveal or hide children in place.")]),
                    part("Choose").width(320).of([says("Set a value or change which items belong to a set.")]),
                    part("Run").width(320).of([says("Carry out the command named in the row.")]),
                ])]),
            explained(
                "Read each mark separately",
                "Move the pointer, move keyboard focus, then open a different item. Change only the marks that follow each step.",
            )
            .id("signals")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                part("Hover and press").width(214).of([says("Show where the pointer is or what is being pressed.")]),
                part("Keyboard target").width(214).of([says("Show which item will receive the next key.")]),
                part("Selection").width(214).of([says("Mark the item whose details are in view.")]),
                part("Saved choice").width(214).of([says("Keep the chosen value checked while people browse.")]),
                part("Text match").width(214).of([says("Highlight matching words within the item.")]),
                part("Attention").width(214).of([says("Give unread items emphasis even when another row is active.")]),
            ])]),
        ]),
    ])
}

fn reading() -> Part {
    section("What do people compare?").id("reading").of([
        says("Put details that identify one item under its name. Align facts people compare across items in columns. Label a column when the values alone could be ambiguous."),
        stack().of([
            explained(
                "Keep rows in a group the same height",
                "A taller shortcut separates settings from logins. Even one login gets a compact row. Show a weekly balance when available and reserve status icons for exceptions.",
            )
            .id("logins")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("One login").of([frame("single", client_ui::on_boards::login_rows(LoginSet::Single, 1))]),
                part("All connected").of([frame("healthy", client_ui::on_boards::login_rows(LoginSet::Healthy, 1))]),
                part("No balance for Personal").of([frame("missing", client_ui::on_boards::login_rows(LoginSet::Unreported, 2))]),
                part("Expiring and expired").of([frame("ending", client_ui::on_boards::login_rows(LoginSet::Ending, 1))]),
            ])]),
            explained(
                "Group items when fields differ",
                "On the hub, each provider type supplies different fields. Keep the editable name under Name. Give the type medium weight. Use Body for names, muted Body for values and muted Detail for column headings.",
            )
            .id("types")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Same name, different types").of([frame("mixed", client_ui::on_boards::provider_rows(ProviderSet::Mixed, 5, 329))]),
                part("Same type, different hosts").of([frame("long", client_ui::on_boards::provider_rows(ProviderSet::LongNames, 6, 329))]),
                part("Same name and host").of([frame("same", client_ui::on_boards::provider_rows(ProviderSet::SameHost, 3, 329))]),
            ])]),
            explained(
                "Keep shared facts in one table",
                "In a project, compare workspace sizes and images across provider types. Preserve provider order. Put the type and its details in Connection. Omit the type if the name already says it.",
            )
            .id("machines")
            .of([part("Project settings · Machines").of([frame("project", client_ui::on_boards::machine_table(ProviderSet::Mixed, 746, Some(3)))])]),
            explained(
                "Keep similar items distinct",
                "Test the longest similar names at the available width. On Machines, use 44 px rows while the connection fits. If the column hides host endings 01 and 02, move details below every name together.",
            )
            .id("width")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("880 px · Compare across").of([frame("wide", client_ui::on_boards::machine_table(ProviderSet::LongNames, 880, Some(3)))]),
                part("436 px · Read down").of([frame("narrow", client_ui::on_boards::machine_table(ProviderSet::LongNames, 436, Some(3)))]),
            ])]),
        ]),
    ])
}

fn boundaries() -> Part {
    section("What contains the rows?").id("boundaries").of([
        says("Try removing the frame. If the page, pane or dialog still makes it clear which items and controls belong together, leave it out."),
        stack().of([
            explained(
                "Use the surrounding surface",
                "Give a freestanding row a rounded, inset highlight, as in the sidebar. Use thin dividers when they help the eye follow values across a wide table. Neither group needs an extra panel.",
            )
            .id("pane")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Workspace sidebar").of([scene("list-alder").cut(0, 212, 290, 372)]),
                part("MCP servers").of([scene("settings-mcp").window().cut(526, 42, 778, 354)]),
            ])]),
            explained(
                "Frame controls that work together",
                "A shared frame shows which results the search field filters. In the catalog each service is a separate target. Leave 4 px around the grid even when the search narrows to a single service.",
            )
            .id("catalog")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Browse the catalog").of([frame("all", client_ui::on_boards::mcp_catalog(CatalogView::SearchOrPaste(""), look::shown_dialog))]),
                part("One result").of([frame("drive", client_ui::on_boards::mcp_catalog(CatalogView::SearchOrPaste("drive"), look::shown_dialog))]),
            ])]),
            explained(
                "Follow the edges of a divided list",
                "When each row spans a frame between dividers, let hover fill that width. Cover both adjoining dividers and follow the outer corners at either end. Restore the dividers when the pointer leaves.",
            )
            .id("frame")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Over the only provider").of([frame("only", client_ui::on_boards::directory(Case::One, View::Hover(0), look::shown_dialog))]),
                part("Over a middle provider").of([frame("middle", client_ui::on_boards::directory(Case::Busy, View::Hover(1), look::shown_dialog))]),
            ])]),
        ]),
    ])
}

fn actions() -> Part {
    section("What does a click do?").id("actions").of([
        says("Try clicking the name, then a button inside the row. If only the button acts, only the button should respond."),
        stack().of([
            explained(
                "Signal another level",
                "A trailing chevron can show that a row leads to another level. OAuth providers open their clients. Align addresses to distinguish paths on one host. In the client list only Edit responds.",
            )
            .id("open")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Pick an issuer").of([frame("paths", client_ui::on_boards::directory(Case::Paths, View::Providers, look::shown_dialog))]),
                part("Manage its clients").of([frame("clients", client_ui::on_boards::directory(Case::Paths, View::Clients(0), look::shown_dialog))]),
            ])]),
            explained(
                "Keep expansion separate from selection",
                "Change the parent icon as children appear or disappear. Indentation and guides show which items belong to it. Closing src hides the row for model.rs and leaves its editor tab open.",
            )
            .id("expand")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Inside src").of([scene("list-file").cut(0, 40, 432, 408)]),
                part("After collapsing src").of([scene("list-folder-closed").window().cut(290, 40, 1030, 408)]),
            ])]),
            explained(
                "Separate the button from the row action",
                "On a server row, only the menu button lights up. A workspace row opens the workspace and also offers Archive. Moving onto Archive highlights the button. Clicking it acts on aspen while alder stays open.",
            )
            .id("buttons")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Only the menu").of([scene("table-server-menu").window().cut(526, 118, 778, 280)]),
                part("Over aspen").of([scene("row-end").cut(0, 212, 290, 372)]),
                part("Over Archive").of([scene("list-archive").cut(0, 212, 290, 372)]),
            ])]),
            explained(
                "Choose a value",
                "A check identifies the current value. Use checkboxes when several items can belong to a set. Make the whole option clickable and keep the mark when keyboard focus moves.",
            )
            .id("choose")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("One default").of([scene("settings-git-default").window().cut(310, 40, 1000, 400)]),
                part("Several choices").of([stack().width(280).of([frame("choices", look::on_boards::choice_values())])]),
            ])]),
            explained(
                "Run the active command",
                "Use a verb and highlight the command Enter will run. The palette repeats the action in the footer. Arrow keys skip headings that only describe a group. Text matches stay visible as the target moves.",
            )
            .id("run")
            .of([stack().of([
                part("New terminal").of([scene("list-second-command").window().cut(224, 70, 872, 326)]),
                part("Down skips the project heading").of([scene("list-next-group").window().cut(224, 70, 872, 326)]),
            ])]),
        ]),
    ])
}

fn marks() -> Part {
    section("What stays marked?").id("marks").of([
        says("Keep the current item, the keyboard target, a saved value and a text match distinct. Each signal lasts as long as the thing it represents."),
        stack().of([
            explained(
                "Keep the current item visible",
                "Hover follows the pointer. Selection stays on the open item. A brighter workspace title asks for attention. In Settings, inspecting a different provider leaves the hub default alone.",
            )
            .id("current")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Point at aspen with alder open").of([scene("row-end").id("hover").cut(0, 212, 290, 372)]),
                part("Inspect Release builds").of([scene("settings-provider-connection").window().cut(300, 32, 1000, 450)]),
            ])]),
            explained(
                "Distinguish preview from opening",
                "Keep the selection visible while people inspect results. In transcript search a click previews an exchange. The selected row identifies the workspace and highlighted words locate the match. Enter opens the message.",
            )
            .id("preview")
            .of([scene("transcript-groups").window()]),
            explained(
                "Mark matches within the item",
                "Moving between matches in one item leaves its row selected. In transcript search the preview moves to the next match. Selecting another workspace moves the row highlight too.",
            )
            .id("match")
            .of([stack().of([
                part("Second match in the same workspace").of([scene("list-next-match").window().cut(132, 70, 1056, 370)]),
                part("First match in the next workspace").of([scene("list-next-workspace").window().cut(132, 70, 1056, 370)]),
            ])]),
            explained(
                "Preserve context as space narrows",
                "Adapt each group together. In the narrow palette every workspace gets two lines. Commands stay on one. When the preview replaces transcript results, Back returns to the same workspace.",
            )
            .id("compact")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Palette at 480 px").of([scene("palette-compact").window().cut(0, 70, 480, 720)]),
                part("Results at 480 px").of([scene("transcript-results").window().cut(0, 70, 480, 514)]),
                part("Preview at 480 px").of([scene("transcript-preview").window().cut(0, 70, 480, 514)]),
            ])]),
        ]),
    ])
}

pub fn collections() -> Board {
    board("Collections").status(Status::Ready).of([
        says("Decide what people compare, what contains the rows, what a click does and what stays marked. Use List rows for typography, spacing, sizes and interaction states."),
        overview(),
        reading(),
        boundaries(),
        actions(),
        marks(),
    ])
}
