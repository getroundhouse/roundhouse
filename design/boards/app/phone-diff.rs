// Reading a workspace diff from a phone.
use board::prelude::*;

pub fn phone_diff() -> Board {
    board("The diff on iPhone").status(Status::Ready).of([
        says("Review the whole workspace from any chat. Return to the conversation without losing your place."),
        section("Choosing a file").id("files").of([
            says("Open the list first so a large change is easy to scan. Skip it for a single file. Filter by path or fold a folder."),
            across().gap(Space::XXLarge).of([scene("phone/changes-chat"), scene("phone/changes"), scene("phone/changes-filtered")]),
        ]),
        section("Reading a file").id("reader").of([
            says("Long lines wrap. A minus sign marks a removed line with its old number. Tap a fold to read nearby lines. The up and down arrows jump between edits."),
            across().gap(Space::XXLarge).of([scene("phone/diff"), scene("phone/diff-context"), scene("phone/diff-next")]),
            says("Keep the file arrows fixed on the right so you can tap through files without moving your thumb. Show the edit arrows on the left only when there’s more than one edit. Changes returns to your place in the list. Chat returns directly to your draft."),
            across().gap(Space::XXLarge).of([scene("phone/diff-short"), scene("phone/diff-binary")]),
        ]),
    ])
}
