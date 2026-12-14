// Settings that change a preference, open a page or let someone compare records.
use board::prelude::*;
use client_ui::build_history::Layout as HistoryLayout;
use client_ui::on_boards::{AccountLayout, HistoryImage};

fn existing() -> Part {
    section("What takes the click").id("patterns").of([
        says("Give a whole row a hover and a chevron when it leads somewhere. For a setting or a record, give feedback on the control that will act."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("A setting has one control").of([
                screen("settings").built("rows-current").cut(510, 40, 810, 308),
                says("General has room to explain the consequences of a switch. Two switches can have different amounts of help.").width(700),
            ]),
            part("A destination has one hit target").of([
                screen("settings-machine-providers").built("rows-current").cut(510, 40, 810, 308),
                says("The pointer is over Local. The name, status and chevron all open the same page.").width(700),
            ]),
        ]),
    ])
}

fn accounts() -> Part {
    question("Q3", "How should Agents organize accounts?").options(Arrange::Across).of([
        says("Find the login that’s about to expire and see what’s left on Work before choosing it for new chats. A second agent illustrates how the page would grow."),
        option("together", "A   All defaults, then all accounts").of([
            frame("all-accounts", client_ui::on_boards::account_rows(AccountLayout::Together)),
            cost("The defaults stay together, but you have to match a name in a picker to an account farther down."),
        ]),
        option("by-agent", "B   Each agent with its accounts").of([
            frame("grouped-accounts", client_ui::on_boards::account_rows(AccountLayout::ByAgent)),
            cost("Each agent repeats the headings. You may have to scroll to see the next default."),
        ]),
        option("account-list", "C   A list under each agent").of([
            frame("account-details", client_ui::on_boards::account_rows(AccountLayout::Details)),
            cost("The login source fits under any name, even in a narrow pane. The extra lines push the next agent farther down."),
        ]),
        recommend(
            "by-agent",
            "Choose the account where you can see its limits and login state. Keep the source visible on each row and leave the menu off logins the hub can’t manage.",
        ),
    ])
}

pub fn settings_rows() -> Board {
    board("Rows in Settings").status(Status::Exploring).of([
        says("General explains a setting. Machine providers takes you to another page. History and Agents need to help you compare several things at once."),
        existing(),
        decided("2026-12-13", "A · One menu per build keeps actions in a consistent place. The latest log stays on Base image.").name("Q1 · Where the actions go"),
        decided("2026-12-13", "B · Align status, duration and disk use. Keep the build reason, age and revisions together.").name("Q2 · How builds line up"),
        section("What the menu offers").id("menus").of([
            says("View build log opens the output under the build. Roll back and Delete image each ask you to confirm. Deleting the image in use tells you which image takes over or when Roundhouse will build again."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Failed or removed").of([frame("log-only", client_ui::on_boards::image_actions(HistoryImage::Failed, look::shown_menu))]),
                part("In use").of([frame("in-use", client_ui::on_boards::image_actions(HistoryImage::Current, look::shown_menu))]),
                part("Available").of([frame("available", client_ui::on_boards::image_actions(HistoryImage::Available, look::shown_menu))]),
            ]),
        ]),
        section("Comparing builds").id("columns").of([
            says("A rebuild can fail while an earlier image stays in use. Disk use and duration have their own columns when there’s room."),
            frame("build-columns", client_ui::on_boards::build_rows(HistoryLayout::Columns)),
        ]),
        section("With less room").id("narrow").of([
            says("Keep the status and menu in place. Let the details wrap underneath the build before dropping useful information."),
            frame("build-narrow", client_ui::on_boards::build_rows(HistoryLayout::Narrow)),
        ]),
        accounts(),
        section("Today’s settings in context").id("windows").of([
            says("These windows show where each pattern already occurs. A page can combine preferences, destinations and records."),
            grid(2).gap(Space::XXLarge).of([
                screen("settings").built("rows-current").window(),
                screen("settings-machine-providers").built("rows-current").window(),
                screen("settings-build-actions").built("history-columns").window(),
                screen("settings-agents").built("rows-current").window(),
                screen("settings-git").built("rows-current").window(),
                screen("settings-mcp").built("rows-current").window(),
                screen("settings-project").built("rows-current").window(),
                screen("settings-providers").built("rows-current").window(),
                screen("settings-notifications").built("rows-current").window(),
                screen("settings-permissions").built("rows-current").window(),
                screen("settings-voice").built("rows-current").window(),
                screen("settings-agents-in-reserve").built("rows-current").window(),
            ]),
        ]),
    ])
}
