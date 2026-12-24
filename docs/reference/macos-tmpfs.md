# Concurrent renames on macOS

**On macOS 27.3 tmpfs, `rename` can return `ENOENT` when several writers replace the same file.** Each writer can have a separate source file and the folder can stay in place throughout.

Four threads each wrote 50 files in one folder and renamed each onto the same name. In repeated runs on a case-insensitive `mount_tmpfs` volume, the write succeeded and the rename sometimes failed. Both paths still named files of the expected size immediately after the failure.

The [browser](../../crates/browser/src/launch/browser.rs) already has Chrome's user agent when it [saves a copy](../../crates/browser/src/builds/folder.rs). Each start writes a separate temporary file and renames it into place once complete. If saving fails, the browser logs the error and starts with the value Chrome supplied. A later start asks Chrome again if it finds no usable copy.
