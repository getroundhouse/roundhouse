use board::prelude::*;
use client_ui::on_boards::StartView;

fn window(id: &'static str, view: StartView) -> Part {
    holder(id, client_ui::on_boards::workspace_start(view)).of([
        scene("workspace-one-sidebar").cut(0, 0, 289, 128),
        scene("sidebar-on-home").cut(0, 164, 289, 127),
        scene("sidebar-on-home").cut(0, 291, 289, 308),
        scene("sidebar-on-home").cut(0, 815, 289, 45),
    ])
}

pub fn workspace_starts() -> Board {
    board("New workspace").status(Status::Ready).of([
        says("Open a focused composer in the main pane. Keep the draft when the person leaves. Wait to create a worktree until they send a prompt or choose Create empty workspace."),
        section("Choose where to work").id("draft").of([
            says("Show the project first. Offer a provider menu when there’s a choice. Keep the empty action on the right, moving it up beside the heading when space is tight."),
            says("While workspaces use one repository, show a picker for projects with several. Once workspaces include every repository in the project, remove the picker. The project alone determines which repositories the workspace gets."),
            across().gap(Space::XLarge).of([
                part("Several repositories and providers").of([window("centered", StartView::Blank)]),
                part("One repository and one provider").of([window("simple", StartView::Simple)]),
                part("Long names in a narrow window").of([window("narrow", StartView::Narrow)]),
            ]),
        ]),
        section("Start with a prompt").id("send").of([
            says("Hide Create empty workspace as soon as writing, dictation or attaching starts. Bring it back when the draft is clear. Return sends words or files. An empty Return does nothing."),
            across().gap(Space::XLarge).of([
                part("Ready to send").of([window("written", StartView::Written)]),
                part("Files alone can start a chat").of([window("files", StartView::Files)]),
            ]),
        ]),
        section("Lift into the chat").id("lift").of([
            says("Keep the composer focused. Slide it down, then widen it as the first prompt lifts into the chat. Finish together over LIFT. Select the new row immediately and keep that row as the hub fills it in. If the person leaves, stay where they went."),
            across().gap(Space::XLarge).of([
                part("Partway through Lift").of([window("lift-frame", StartView::Lifting)]),
                part("Waiting for the worktree").of([window("creating", StartView::Creating)]),
                part("A separate draft during setup").of([window("followup", StartView::Setup)]),
            ]),
            says("Carry words that keep their line breaks. Enlarge images into their previews. When file chips move below images, fade them in there. If the draft scrolls or clips, reveal the prompt in place with its last lines visible. Reduce Motion puts everything in place at once and keeps the fades."),
            says("Keep the prompt dim until the agent takes it. Replace the preview with the chat as soon as it can show the same work. Setup and delivery follow the chat’s usual rules."),
        ]),
        section("Start without a prompt").id("empty").of([
            says("Move the composer into place and leave the chat empty. The person can open files or a terminal as soon as the workspace is ready."),
            window("empty-chat", StartView::Empty),
        ]),
        section("Keep both drafts").id("recovery").of([
            says("If creation fails, keep the complete draft in New workspace. If only sending failed, retry in the new chat. If a file couldn’t transfer, keep the whole draft at its source. Preserve anything typed meanwhile separately."),
            across().gap(Space::XLarge).of([
                part("No workspace was created").of([window("refused", StartView::Refused)]),
                part("The first prompt is in the chat").of([window("unsent", StartView::Unsent)]),
                part("Files are still in New workspace").of([window("transfer", StartView::Transfer)]),
            ]),
        ]),
    ])
}
