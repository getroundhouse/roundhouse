// One location for the repositories, worktrees and temporary files Local creates on the hub computer.
use board::prelude::*;
use client_ui::on_boards::FolderChange;

fn placement() -> Part {
    section("Local on Mac Studio").id("local").of([
        says("General shows the storage folder for all projects. Open Git to choose whose GitHub login Local uses. Git settings opens the hub’s accounts."),
        across()
            .gap(Space::XXLarge)
            .align(Align::Start)
            .of([part("General").of([scene("settings-storage").window()]), part("Git").of([scene("local-on-studio").window()])]),
    ])
}

fn choosing() -> Part {
    section("Change the storage folder").id("choose").of([
        says("Open Machine providers, then Local. Under Storage folder on General, choose Change… to open the dialog. Cancel discards the edit."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Start with the default").of([scene("settings-storage-default").window()]),
            part("Browse or type a path on this Mac").of([scene("settings-storage-browse").window()]),
        ]),
        part("From a paired desktop").of([
            says("Enter a path on the hub computer. Keep its name beside the field and offer Browse… only on the hub computer itself."),
            scene("settings-storage-paired").window(),
        ]),
    ])
}

fn saving() -> Part {
    section("Check the folder on the hub").id("save").of([
        says("Save checks write access. Keep the path available to correct if the check fails. Use default fills in the hub’s original path and waits for Save."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Checking access").of([frame("checking", client_ui::on_boards::storage_dialog(FolderChange::Checking, look::shown_dialog))]),
            part("Permission denied").of([frame("denied", client_ui::on_boards::storage_dialog(FolderChange::Denied, look::shown_dialog))]),
            part("Return to the default").of([frame("reset", client_ui::on_boards::storage_dialog(FolderChange::Reset, look::shown_dialog))]),
        ]),
    ])
}

fn current() -> Part {
    section("After saving").id("current").of([
        says("A new workspace can use this folder while its project keeps an existing clone on the previous drive. Restoring a workspace uses its original path."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("A long path in a narrow window").of([scene("settings-storage-narrow").window()]),
            part("The hub is connected, but the drive is missing").of([frame("missing", client_ui::on_boards::unavailable_storage())]),
        ]),
        says("Keep the selected path visible. Retry checks the same folder after the drive is reconnected. Never fall back to the internal disk."),
    ])
}

pub fn local_storage() -> Board {
    board("Local storage").status(Status::Ready).of([
        says("Choose one folder on the hub computer for new Local workspaces, managed clones and temporary files. The hub keeps its data directory and other providers keep their storage."),
        placement(),
        choosing(),
        saving(),
        current(),
    ])
}
