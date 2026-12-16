// Archiving and restoring projects, changing their repositories, and deleting archived work.
use board::prelude::*;
use client_ui::on_boards::ArchivePrompt;

fn confirmation(choice: Variant<ArchivePrompt>) -> Part {
    frame("prompt", client_ui::on_boards::archive_prompt(choice.value(), look::shown_dialog))
}

fn in_settings() -> Part {
    section("Archived projects in Settings").id("in-settings").of([
        says("When the hub has archived projects, point anywhere on the Projects heading or use Tab to reveal Archived. Keep it visible while the archive is open and on touch screens."),
        across().gap(Space::XXLarge).of([
            part("At rest").of([screen("settings-project-general").id("at-rest-heading").cut(0, 384, 290, 196)]),
            part("Hover").of([screen("archived-projects-hover").id("hover-heading").cut(0, 384, 290, 196)]),
            part("Open").of([screen("archived-projects").id("open-heading").cut(0, 384, 290, 196)]),
        ]),
        says("Settings search also finds Archived projects."),
        screen("settings-project-general").id("general"),
    ])
}

fn archive() -> Part {
    section("Archive a project").id("archive-project").of([
        says("Choose Archive project in General. Archiving keeps branches and chats and removes worktrees, including ignored files. If work could be lost, give one short warning. People can cancel to check their work."),
        each(variants([ArchivePrompt::Archive, ArchivePrompt::Busy, ArchivePrompt::Archiving, ArchivePrompt::Interrupted])).draws(confirmation),
        says("Cancel or press Enter to leave everything as it is. Once archiving starts, closing the dialog lets it finish in the background. If archiving fails, keep the project active and retry only the remaining work."),
    ])
}

fn archived() -> Part {
    section("Find it again").id("find").of([
        says("Archived opens a single list for this hub. Restore brings a project back to General with its settings and repositories. Its workspaces stay archived. The menu can open Home filtered to this project."),
        across().gap(Space::XXLarge).of([
            screen("archived-projects").id("archived-settings"),
            screen("archived-projects-menu").id("project-menu-settings"),
            screen("archived-projects-empty").id("empty-settings"),
        ]),
        says("The last restore or deletion can leave this page empty. Hide the entry when the person leaves it and there are no more archived projects."),
    ])
}

fn repositories() -> Part {
    section("Take a repository out").id("repositories").of([
        says("Open the row menu in Repositories or change several selections in Manage repositories. The rows keep their height. A change to the checkboxes waits for Save."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("One repository").of([screen("repository-actions").id("quick")]),
            part("Manage repositories").of([screen("repository-replacement").id("manage-selection")]),
            part("Last repository").of([screen("repository-required").id("last-selection")]),
        ]),
        says("Archive each workspace that uses a removed repository as a whole, including its work in any other repository. Keep its history searchable and leave other projects alone."),
        each(variants([ArchivePrompt::Remove, ArchivePrompt::Replace, ArchivePrompt::LastRepository])).draws(confirmation),
        says("Use the same checks for active work as when archiving the project. Cancel preserves the selections. Replace the last repository in the same save, or go from its row menu to the project archive confirmation. A project always has a repository."),
    ])
}

fn workspaces() -> Part {
    section("Open a workspace from Home or Search").id("workspaces").of([
        says("Read an archived workspace without restoring it. The menu beside Restore workspace is also where a person can delete just this workspace."),
        across()
            .gap(Space::XXLarge)
            .of([screen("archived-workspace").id("history-workspace"), screen("archived-workspace-menu").id("history-menu-workspace")]),
        says("Restore normally needs no question. Ask before bringing back a project or adding a missing repository. Restore only the workspace the person chose."),
        each(variants([ArchivePrompt::RestoreProject, ArchivePrompt::RestoreRepository, ArchivePrompt::RestoreBoth])).draws(confirmation),
    ])
}

fn delete() -> Part {
    section("Delete permanently").id("delete").of([
        says("Only archived items offer permanent deletion. Deleting a project removes managed clones unless another project or workspace needs them. Leave the person’s folders and GitHub alone."),
        each(variants([ArchivePrompt::DeleteProject, ArchivePrompt::DeleteWorkspace])).draws(confirmation),
    ])
}

pub fn project_archive() -> Board {
    board("Archive projects and workspaces").status(Status::Ready).of([
        says("Put a project away, take out a repository, or bring work back. Deleting a project or workspace for good is a separate choice in its archive."),
        in_settings(),
        archive(),
        archived(),
        repositories(),
        workspaces(),
        delete(),
    ])
}
