// A call in the chat, the diff against the base and the editable file.
use board::prelude::*;

fn pane(id: &'static str, source: &'static str, height: u16) -> Part {
    scene(source).window().cut(290, 40, 718, height).id(id)
}

fn pair() -> Part {
    across().gap(Space::XXLarge).align(Align::Start)
}

fn hover() -> Part {
    section("Pause on the filename").id("hover").of([
        says("Read the first edit while the next one stays in sight. The preview sits above the chip, with a gap so the pointer can still reach the whole row."),
        says("The header names the file and the preview shows what changed in this call. Moving across the row keeps the same preview in place."),
        scene("edit-in-chat").window().id("chat-window"),
        pair().of([
            part("Before hovering").of([pane("rest", "edit-at-rest", 440)]),
            part("Over the filename").of([pane("chip", "edit-in-chat", 440)]),
        ]),
    ])
}

fn expand() -> Part {
    section("Stay in the conversation").id("expand").of([
        says("Click anywhere else on the row to keep this edit open alongside the conversation. An open row has no hover preview."),
        says("Find can open an edit at a match. Select and copy any passage, or use Copy to take the added lines without numbers or marks."),
        pair().of([
            part("Over Edit").of([pane("verb", "edit-row", 440)]),
            part("Both edits open, with 20 found in the first").of([pane("both", "edit-found", 600)]),
        ]),
        says("One edit can touch distant parts of a file. Move onto the preview to scroll from the timeout to its test. The filename and change count stay put."),
        pair().id("larger-edit").of([
            part("Hover · the timeout").of([pane("first-change", "edit-large", 308)]),
            part("Scroll in the preview · the test").of([pane("last-change", "edit-scrolled", 308)]),
        ]),
        part("Open the row to keep both changes in the chat").of([pane("all-changes", "edit-expanded", 610)]),
    ])
}

fn open() -> Part {
    section("Click the filename").id("open").of([
        says("Open the same workspace diff as Changes, near this edit when its lines can still be located. The first call raised the timeout to 20. The change up for review raises it to 30."),
        says("Comments belong here. Returning to the chat keeps its open rows and scroll position."),
        part("The workspace diff · 10 to 30 seconds").of([scene("edit-diff").window().id("diff-window")]),
        part("Switch to File · the cursor is on line 9").of([scene("edit-file").window().id("file-window")]),
    ])
}

fn switch() -> Part {
    section("Move between File and Diff").id("switch").of([
        says("Keep both choices in the same spot at the right, even in a view with no menu beside them. File shows the current code. Diff shows the change against the base. Switching leaves the sidebar alone."),
        says("Follow the same line where possible, or the nearest surviving line for a deletion. Keep the caret, opened folds and comment draft when you come back."),
        pair().id("same-line").of([
            part("File · edit line 9").of([pane("file", "edit-file", 460)]),
            part("Diff · review line 9").of([pane("diff", "edit-diff", 460)]),
        ]),
        says("Keep the relative path under the tabs so the folder distinguishes files with the same name. Hover over the path to copy it."),
        says("Put each view’s own switch just before File and Diff. In a diff, its icons show changes in one column or side by side. The arrows before them show or collapse unchanged lines in either layout."),
        pair().id("arrows").of([
            part("Show the rest of the file").of([pane("show-lines", "edit-show-lines", 206)]),
            part("Return to the changes").of([pane("fold-lines", "edit-fold-lines", 206)]),
        ]),
        pair().id("direct").of([
            part("One column · copy the path").of([pane("copy", "edit-copy", 460)]),
            part("Side by side · unchanged lines folded").of([pane("split", "edit-split", 460)]),
        ]),
        pair().id("layouts").of([
            part("One column · whole file").of([pane("context", "edit-context", 564)]),
            part("Side by side · whole file").of([pane("split-context", "edit-split-context", 668)]),
        ]),
        says("For Markdown, the eye shows the formatted document. It shows the whole file, so leave out the arrows."),
        pair().id("markdown").of([
            part("Markdown · unified").of([pane("markdown-source", "edit-markdown", 540)]),
            part("Markdown · rendered").of([pane("rendered", "edit-rendered", 540)]),
        ]),
        pair().of([
            part("Diff · View options").of([pane("diff-options", "edit-diff-options", 206)]),
            part("File · View options").of([pane("file-options", "edit-file-options", 206)]),
        ]),
    ])
}

fn paths() -> Part {
    section("Where the filename leads").id("paths").of([
        says("Reads, search matches and links in replies open File at the line named. A successful edit, write, move or deletion opens Diff. A move uses the new name."),
        says("Open a patch to choose a file. The summary covers every change in this call. Each heading opens that file’s workspace diff."),
        pair().of([
            stack().gap(Space::Large).of([
                part("One file at a time").of([scene("tool-patches").cut(0, 100, 878, 174).id("one")]),
                part("An edit that failed").of([scene("tool-failures").cut(0, 68, 880, 300).id("failed")]),
                says("An unsuccessful call shows what was attempted when opened. Its filename opens the file if available.").width(690),
            ]),
            part("Two files in one call").of([scene("tool-files-typed").cut(0, 24, 880, 466).id("patch")]),
        ]),
    ])
}

fn limits() -> Part {
    section("When space runs out").id("limits").of([
        says("Prefer the space above the chip. If even a short preview won’t fit, keep the chip clear and use the free space beside it. A narrow window may only have room below."),
        says("A short edit fits without a scrollbar. For a longer edit, show the scrollbar and part of the next line. Scroll the preview only while the pointer is over it. Touch opens the row directly."),
        pair().of([
            part("Narrow chat · shift the preview left").of([scene("edit-narrow-chat").window().cut(0, 40, 480, 460).id("small-chat")]),
            part("Narrow file tab · copy the path").of([scene("edit-narrow").window().cut(0, 40, 480, 404).id("narrow")]),
        ]),
        pair().id("near-top").of([
            part("At the top · room beside the chip").of([pane("top", "edit-top", 352)]),
            part("At the top · only room below").of([scene("edit-narrow-top").window().cut(0, 40, 480, 352).id("small-top")]),
        ]),
    ])
}

fn unavailable() -> Part {
    section("When only one view is available").id("unavailable").of([
        says("Show the switch only when both views exist. When an edit has no diff left to show, open the file at the edited line. Mark a file Git ignores before its path, since Git keeps no diff of it."),
        pair().id("no-diff").of([
            part("Unchanged · opened from All files").of([pane("unchanged", "edit-unchanged", 320)]),
            part("Reverted to the base").of([pane("reverted", "edit-reverted", 320)]),
            part("Ignored by Git").of([pane("ignored", "edit-ignored", 320)]),
        ]),
        pair().of([
            part("Deleted · unified").of([pane("deleted", "edit-deleted", 456)]),
            part("Deleted · split").of([pane("deleted-split", "edit-deleted-split", 540)]),
        ]),
        part("A save blocks the switch").of([
            says("Switching away from File saves what you typed. A failed save leaves your edits and the recovery controls in view.").width(598),
            scene("file-not-saved").cut(0, 0, 598, 196).id("unsaved"),
        ]),
    ])
}

pub fn inspect_an_edit() -> Board {
    board("Inspect an edit").status(Status::Ready).of([
        says("Follow two edits to the same timeout from the chat to the file tab."),
        hover(),
        expand(),
        open(),
        switch(),
        paths(),
        limits(),
        unavailable(),
    ])
}
