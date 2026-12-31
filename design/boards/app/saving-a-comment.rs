// File and Diff share one comment editor in each workspace.
use board::prelude::*;
use client_ui::on_boards::CommentSave;

fn pair() -> Part {
    across().align(Align::Start).gap(Space::XXLarge)
}

fn file(state: CommentSave) -> Part {
    stack().id("file").width(598).of([
        holder("lines", client_transcript::on_boards::excerpt(336)).of([scene("file-comment-draft").cut(0, 0, 598, 336)]),
        frame("draft", client_ui::on_boards::comment_save(state)),
        holder("below", client_transcript::on_boards::excerpt(96)).of([scene("file-comment-draft").cut(0, 468, 598, 96)]),
    ])
}

fn saving() -> Part {
    section("Press Enter in File").id("saving").of([
        says("Keep the words, range and scroll position until the save finishes. Let people select and copy the text while it’s read-only. Ignore another Enter. Escape won’t undo a save in progress."),
        says("Only starting or editing another comment in this workspace waits. Keep navigation, chat and other workspaces available."),
        pair().of([
            part("A new comment")
                .width(598)
                .of([holder("before", client_transcript::on_boards::excerpt(564)).of([scene("file-comment-draft").cut(0, 0, 598, 564)])]),
            part("Waiting for the hub").of([reuse("add", file(CommentSave::Adding))]),
        ]),
        says("On confirmation, replace just this draft with the saved note. Drop the guide and show Add to chat. Leave focus in the code unless the person has moved on."),
    ])
}

fn next() -> Part {
    section("Try another + in Split Diff").id("next").of([
        says("An edit on removed lines is saving. Pressing + on the right explains the wait beside the line. Keep the first range. Skip the drag and leave the keyboard where it was."),
        stack().id("second").width(898).of([
            holder("code", client_transcript::on_boards::excerpt(256)).of([
                scene("range-removed").cut(0, 0, 898, 256),
                stack()
                    .at(490, 166)
                    .width(16)
                    .of([holder("plus", client_transcript::on_boards::excerpt(16)).of([scene("range-hover").cut(65, 226, 16, 16)])]),
                stack().at(508, 176).width(346).of([frame("wait", client_ui::on_boards::comment_wait(look::shown_tooltip))]),
            ]),
            frame("editing", client_ui::on_boards::comment_save(CommentSave::Editing)),
            holder("rest", client_transcript::on_boards::excerpt(184)).of([scene("range-removed").cut(0, 388, 898, 184)]),
        ]),
        says("Give the same explanation at another comment’s Edit action. Show it on activation by pointer or keyboard. Clear it when the wait ends. Let the person press again. Never replay the click."),
    ])
}

fn outcomes() -> Part {
    section("Keep the draft").id("outcomes").of([
        says("Restore editing and the usual shortcuts when the save stops. Keep the submitted words and the exact lines. Show the explanation outside the scrolling text. Only show the focus edge and Enter shortcut when the editor has focus."),
        pair().of([
            part("The hub refused the save").width(598).of([
                reuse("refused", file(CommentSave::Refused)),
                says("Include a useful reason when known. The usual Comment action makes another attempt. For an edit, keep Save if the original hasn’t changed."),
            ]),
            part("The save timed out").width(598).of([
                reuse("timeout", file(CommentSave::TimedOut)),
                says("A copy may already exist. Show saved comments on these lines. Never retry automatically."),
            ]),
        ]),
        says("If someone tries + or Edit again, show “Save or cancel the draft on lines 23–27 first.” Include the filename when needed. Cancel removes only the draft, even if a saved copy arrives later."),
    ])
}

fn removed(state: CommentSave) -> Part {
    stack().width(449).id("column").of([
        holder("old", client_transcript::on_boards::excerpt(152)).of([scene("range-removed").cut(0, 104, 449, 152)]),
        frame("revised", client_ui::on_boards::comment_save(state)),
        holder("after", client_transcript::on_boards::excerpt(156)).of([scene("range-removed").cut(0, 388, 449, 156)]),
    ])
}

fn edits() -> Part {
    section("Return to an edit in Diff").id("edits").of([
        says("After a timeout, show the current draft and the saved comment on the same side of the diff. A timeout alone says nothing about deletion."),
        pair().of([
            part("The save timed out").width(449).of([
                reuse("compare", removed(CommentSave::EditTimedOut)),
                says("Once the current comment loads, show it below the draft for comparison. Save still edits that comment. Cancel keeps the saved version."),
            ]),
            part("The original was deleted").width(449).of([
                reuse("gone", removed(CommentSave::Deleted)),
                says("The hub refused the edit and deletion is confirmed. Switch from Save to Comment. Only an explicit submission creates a new comment."),
            ]),
        ]),
        says("If someone else changed the saved comment, keep Save unavailable. Let the person copy their edit and start from the current version."),
    ])
}

fn away() -> Part {
    section("Return from chat").id("away").of([
        says("If the editor is out of sight, show one timed toast without taking focus. Skip it if the explanation is already visible. Closing it leaves the draft and its way back intact."),
        pair().of([
            part("While typing in chat · 928 pt").width(928).of([holder("toast", client_transcript::on_boards::excerpt(224)).of([
                scene("notice-narrow").cut(0, 636, 928, 224),
                stack().at(552, 0).width(360).height(152).justify(Justify::End).of([frame(
                    "notice",
                    look::toast("comment", look::ToastKind::Warning, "Comment save timed out.")
                        .detail("model.rs · Lines 23–27")
                        .action(look::button("show", ButtonKind::Outlined, ControlSize::Small, "Show comment")),
                )]),
            ])]),
            part("After the toast closes").width(480).of([
                stack().id("tab").width(480).fill(Color::pane()).of([frame("tabs", client_ui::on_boards::comment_tabs())]),
                says("If the tab still shows this file, mark it until the draft is resolved. Show comment goes straight to the lines. Return to Diff for removed lines."),
            ]),
        ]),
    ])
}

fn later() -> Part {
    section("If the tab was closed or replaced").id("later").of([
        says("Move the warning to the affected workspace. Open it without switching workspaces. Keep Copy text available even when the lines can’t be opened. Respect unsaved changes in the file that’s open now."),
        pair().of([
            part("Back in another workspace").width(290).of([stack().id("row").width(290).of([
                holder("neighbors", client_transcript::on_boards::excerpt(128)).of([scene("notice-workspaces").window().cut(0, 287, 290, 128)]),
                frame("workspace", client_ui::on_boards::comment_workspace()),
            ])]),
            part("Open the warning").width(328).of([frame("return", client_ui::on_boards::comment_details())]),
        ]),
        says("Clear the warning and any toast for this draft when it’s saved, cancelled or replaced. A late reply must never bring back the old draft or change the new one."),
    ])
}

pub fn saving_a_comment() -> Board {
    board("Saving a comment").status(Status::Ready).of([
        says("File and Diff share one comment draft per workspace. The last draft written to the hub wins across devices. Keep recovery with that draft only."),
        saving(),
        next(),
        outcomes(),
        edits(),
        away(),
        later(),
    ])
}
