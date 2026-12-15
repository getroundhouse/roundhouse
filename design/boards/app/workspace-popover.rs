// Where the workspace title opens its card. The stations board shows what the train opens.
use board::prelude::*;
use client_ui::on_boards::WorkspaceView;

pub fn workspace_popover() -> Board {
    board("Workspace popover").status(Status::Ready).of([
        says("Rest the pointer on the workspace title to copy its name, path or link and see where the workspace runs."),
        section("Under the workspace title").id("placement").of([
            says("The card stays open as the pointer moves from the title to a button."),
            holder("workspace", client_ui::on_boards::over_workspace()).of([screen("titles-in-the-sidebar").window()]),
            part("Opening and closing").width(1204).of([says(
                "Passing over the title leaves the card closed. It opens after a pause and closes once the pointer has left both the title and the card. The card uses OPENS and CLOSES.",
            )]),
        ]),
        section("Workspace details").id("details").of([
            says("Hover over Name to show Copy beside the workspace name. The train stays at the far right. Hover over Path to show Copy at the end of that row."),
            says("Both buttons show when you use the keyboard."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Name and path").width(380).of([
                    says("Copy includes the number in a name and the full path even when only its end fits."),
                    frame("copy", client_ui::on_boards::workspace_popover(WorkspaceView::Station)),
                ]),
                part("A different worker version").width(380).of([
                    says("The worker’s version appears when it differs from the hub’s. The next version follows if known."),
                    frame("moving", client_ui::on_boards::workspace_popover(WorkspaceView::Moving)),
                ]),
                part("Without a path or ports").width(380).of([
                    says("Each row stays hidden until its value is known."),
                    frame("missing", client_ui::on_boards::workspace_popover(WorkspaceView::Missing)),
                ]),
                part("Warnings come first").width(380).of([
                    says("A triangle beside the title signals a warning. Its message and actions appear above Name."),
                    screen("workspace-card-warning").cut(16, 0, 380, 450),
                ]),
            ]),
        ]),
    ])
}
