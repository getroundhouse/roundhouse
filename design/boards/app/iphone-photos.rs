// Adding photos to a chat on iPhone and iPad.
use board::prelude::*;

fn photos(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        part("Tap +").of([scene("phone/chat-photos").cut(0, 474, 402, 400).id("menu")]),
        part("Review before sending").of([scene("phone/chat-paste").cut(0, 474, 402, 400).id("draft")]),
    ])
}

pub fn iphone_photos() -> Board {
    board("Photos on iPhone and iPad").status(Status::Ready).of([
        says("Use the camera, choose several photos from the library or paste copied images into a chat."),
        section("Add photos to a prompt").id("photos").of([
            says("Take Photo opens the system camera. Choose Photos opens the system picker for as many photos as the prompt has room for. Cancel leaves the draft alone."),
            each([Combination::PHONE]).down([Width::Compact]).draws(photos),
            says("The + menu offers photos even when the agent has no plan mode. All photos appear above the text, just like a pasted screenshot."),
        ]),
    ])
}
