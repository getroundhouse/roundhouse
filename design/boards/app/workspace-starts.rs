use board::prelude::*;
use client_ui::on_boards::StartView;
use client_ui::workspace_start::{SetupState, setup};

fn window(id: &'static str, view: StartView) -> Part {
    holder(id, client_ui::on_boards::workspace_start(view)).of([
        scene("workspace-one-sidebar").cut(0, 0, 289, 128),
        scene("sidebar-on-home").cut(0, 164, 289, 127),
        scene("sidebar-on-home").cut(0, 291, 289, 308),
        scene("sidebar-on-home").cut(0, 815, 289, 45),
    ])
}

fn status(id: &'static str, state: SetupState, log: Option<&'static str>) -> Part {
    stack().width(304).fill(Color::pane()).ink(Color::text()).of([frame(id, setup(state, log.map(Into::into)))])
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
            says("Keep the composer focused. Move it down and fit it to the chat as the first prompt lifts into place. Finish together over LIFT. Select the new row immediately and keep that row as the hub fills it in. If the person leaves, stay where they went."),
            says("Leave the same space below the tabs as between chat events. The first prompt and a setup line on its own start at the same height."),
            across().gap(Space::XLarge).of([
                part("Partway through Lift").of([window("lift-frame", StartView::Lifting)]),
                part("Waiting for the worktree").of([window("creating", StartView::Creating)]),
                part("A separate draft during setup").of([window("followup", StartView::Setup)]),
            ]),
            says("Carry words that keep their line breaks. Enlarge images into their previews. When file chips move below images, fade them in there. If the draft scrolls or clips, reveal the prompt in place with its last lines visible. Reduce Motion puts everything in place at once and keeps the fades."),
            says("Lay out the tab and prompt at their final width from the start. Slide the files sidebar in during LIFT. Leave a closed or folded sidebar alone. Keep the prompt dim until the agent takes it."),
            part("With the files sidebar open").of([scene("creating-workspace").window()]),
            says("Reserve the header and the tab’s close button. As soon as the chat can show the same work, fade in the workspace details and sidebar contents over PANEL. Keep the prompt, status and composer in place."),
        ]),
        section("From creation to the first turn").id("setup").of([
            says("Use one row at the height of the agent timer under the waiting prompts, or at the start of an empty chat. Fade in Creating workspace… over OPENS only if creation is still in progress after Lift. Change to Running setup… in place. Once setup finishes, the agent’s usual working line takes over. Skip straight to it when setup has already finished."),
            says("Keep both actions beside the status so they’re easy to find if the script stalls. View log opens the output under the line. Skip setup stops the script and lets waiting prompts through. Stop withdraws this chat’s waiting prompts and leaves setup running."),
            across().gap(Space::XLarge).of([
                part("Waiting for the setup attempt").of([status("identifying", SetupState::Identifying, None)]),
                part("Watching the script").of([status(
                    "log",
                    SetupState::Running,
                    Some("Copying .env.local\n$ npm install\nadded 1,204 packages in 38s\n$ npm run build"),
                )]),
                part("Waiting for the script to stop").of([status("skipping", SetupState::Skipping, None)]),
            ]),
        ]),
        section("When setup fails").id("failure").of([
            says("Keep the warning in the same place. The workspace stays usable and the agent can continue. Show the consequence with the log. A skipped or interrupted script can leave the same record, so only say it failed when it returned an error."),
            across().gap(Space::XLarge).of([
                part("The script returned an error").of([status("failed", SetupState::Failed, None)]),
                part("Skipped or interrupted").of([status("incomplete", SetupState::Incomplete, None)]),
                part("The log is open").of([status(
                    "failure-log",
                    SetupState::Failed,
                    Some("$ pnpm install --frozen-lockfile\nERR_PNPM_OUTDATED_LOCKFILE\npnpm-lock.yaml is out of date with package.json\nProcess exited with code 1"),
                )]),
            ]),
            says("Show the warning once, under the first prompt and before the agent’s reply, or at the start of an empty chat. Run again restarts setup in place. Keep the draft and the agent’s work. Clear the warning and controls on success."),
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
