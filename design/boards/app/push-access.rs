// The workspace popover shows push access above its ordinary details.
use board::prelude::*;
use client_ui::on_boards::PushCase;

fn blocked(id: &'static str, label: &'static str, case: PushCase) -> Part {
    part(label).width(380).of([frame(id, client_ui::on_boards::push_access(case))])
}

fn access() -> Part {
    section("Push access").id("access").of([
        says("Show Push blocked beside the title when the project’s GitHub account can’t push to this repository. People can still try to push."),
        says("Reserve room for the triangle and label before deciding which header controls fit. Shorten the title with an ellipsis. Rest the pointer on either part or Tab to the title to open the same card. Tab through its actions and press Escape to close it."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Beside the title")
                .width(380)
                .of([frame("blocked-title", client_ui::on_boards::push_title("Show PR state in the sidebar"))]),
            part("Narrow header")
                .width(200)
                .of([frame("short-title", client_ui::on_boards::push_title("Keep the timetable visible when the sidebar is narrow"))]),
            part("128 points")
                .width(128)
                .of([frame("tight-title", client_ui::on_boards::push_title("Keep the timetable visible when the sidebar is narrow"))]),
        ]),
        says("Show the repository, the project account if known and GitHub’s reason. Open Settings goes to Git. Clear the warning when the project account can push again or the provider switches to the machine’s login."),
        grid(3).gap(Space::XXLarge).of([
            blocked("refused", "Write access denied", PushCase::Refused),
            blocked("install", "App on this owner", PushCase::Install),
            blocked("owner", "App on another owner", PushCase::OtherOwner),
            blocked("not-found", "Missing or private repository", PushCase::NotFound),
            blocked("token", "Login refused", PushCase::Token),
            blocked("reinstall", "App login refused", PushCase::Reinstall),
            blocked("blocked", "No project account", PushCase::Blocked),
            blocked("both", "Also unable to read the pull request", PushCase::Unseen),
            blocked("long", "Long account and repository", PushCase::Long),
        ]),
        says("Offer installation only where it can help. If the pull request is also unavailable, explain both problems and offer each action once. Keep the triangle alone if only the read warning remains."),
    ])
}

pub fn push_access() -> Board {
    board("Push access").status(Status::Ready).of([
        says("Keep the warning with the workspace, even when there’s no chat open. Its title opens the workspace details."),
        access(),
    ])
}
