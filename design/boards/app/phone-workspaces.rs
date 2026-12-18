// Switching workspaces while keeping a place in the chat.
use board::prelude::*;

pub fn phone_workspaces() -> Board {
    board("Switch workspaces on iPhone").status(Status::Ready).of([
        says("Look around without losing the message you were reading, even after the workspace scrolls out of sight."),
        section("One list").id("drawer").of([
            says("Home fills the screen. Open a workspace and the chat slides over it. Swipe right in the transcript or tap its back arrow to reveal the same list, with the open workspace highlighted."),
            across().gap(Space::XXLarge).of([screen("phone/workspaces"), screen("phone/chat"), screen("phone/workspace-drawer")]),
            says("The chat follows the finger and settles with the panel motion. It lifts into a lighter card with space above and below it. A fine edge and a shadow keep both rounded corners visible against the list. Even a fast swipe stops here. Tap the strip or swipe left to resume. Tap another workspace to switch."),
            says("Swipe the strip right in a separate gesture or tap the drawer’s back arrow to return to Home at the same scroll position. Horizontal scrolling inside the chat keeps its gesture."),
        ]),
        section("Search this hub").id("search").of([
            says("Tap Search or pull down at the top of either list. Choose a recent workspace or a quick action. Type to search across projects. Cancel restores the list or drawer where you left it."),
            across()
                .gap(Space::XXLarge)
                .of([screen("phone/workspace-recent"), screen("phone/workspace-search"), screen("phone/workspace-no-match")]),
        ]),
    ])
}
