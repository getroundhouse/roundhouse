// A file opened from chat can be on the worker's machine outside this worktree.
use board::prelude::*;

fn editing() -> Part {
    section("Inspect a file before editing it").id("editing").of([
        says("Click the filename in a tool call or a link in a reply to open the current file. Click Read to see what the agent received, even if the file is gone. The file tab shows the full path, machine and warning."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Read, search and copy").of([scene("outside-read").cut(0, 0, 598, 297).id("read")]),
            part("Choose Edit file to enable typing").of([scene("outside-edit").cut(0, 0, 598, 297).id("edit")]),
        ]),
    ])
}

fn skill() -> Part {
    section("From a skill to its source").id("skill").of([
        says("Edit file goes straight from the preview to editable source. Use the source button to inspect the text without enabling edits."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Read the skill").of([scene("outside-skill").cut(0, 0, 598, 356).id("preview")]),
            part("Edit the source").of([scene("outside-source").cut(0, 0, 598, 356).id("source")]),
        ]),
    ])
}

fn images() -> Part {
    section("Keep the image with the reply").id("images").of([
        says("When the worker receives a reply that embeds an image by its absolute path, save a copy and show it in the reply. This can put a private image in history before anyone opens the chat."),
        says("Keep showing the saved copy even if the original changes or disappears. If the image couldn’t be kept, show the filename and reason in its place. Never substitute a later version."),
        scene("reply-image-skipped").id("kept-and-skipped"),
        stack().of([
            explained(
                "Which files",
                "Require a regular file. Check its contents to identify the image format. Keep relative paths and worktree symlinks inside the worktree. Existing rules still apply to web addresses, videos, attachments sent to other chats and images in repository documents.",
            ),
            explained(
                "How much to keep",
                "Limit every reply image to 32 MiB on disk, 256 MiB decoded, 32,768 pixels per side and 67,108,864 pixels overall. Keep up to 128 MiB of linked media per event. Count a repeated address once.",
            ),
            explained(
                "When a read stalls",
                "Give all the linked media in an event 10 seconds together. If time runs out, send the text with a reason for each skipped file and keep none of that event’s linked media.",
            ),
        ]),
    ])
}

pub fn outside_files() -> Board {
    board("Files outside the worktree").status(Status::Ready).of([
        says("Open a file on the workspace’s machine from chat. All files still lists only the worktree."),
        editing(),
        skill(),
        section("While you type").id("typing").of([
            says("Save as usual on command or when you leave the editor. Keep the warning visible alongside the save status. Changes to an outside file won’t appear in this workspace’s diff."),
            says("Switching to chat and back keeps editing enabled until you close or replace the file. Each file outside the worktree opens read-only."),
            scene("outside-typed").window().id("window"),
        ]),
        images(),
    ])
}
