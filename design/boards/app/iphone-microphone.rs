// Choosing a dictation microphone on an iPhone.
use board::prelude::*;

pub fn iphone_microphone() -> Board {
    board("Dictation microphone on iPhone").status(Status::Ready).of([
        says("Choose a microphone for all chats on this iPhone. Opening either menu leaves the draft alone and starts no recording."),
        section("Settings › Voice").id("voice").of([
            says("System default lets iOS choose at the start of dictation. Pick a microphone by name to keep using it when other devices connect."),
            says("Pause media while dictating starts off. Turn it on to have iOS interrupt playback until you stop."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Open Microphone").of([screen("phone/mic-menu").cut(0, 49, 402, 376).id("menu")]),
                part("Phone mic and media paused").of([screen("phone/mic-chosen").cut(0, 49, 402, 376).id("chosen")]),
            ]),
        ]),
        section("In a chat").id("composer").of([
            says("Tap to dictate. Touch and hold the mic to change the selection for the next recording. The checkmark follows the same choice in Settings."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Hold the mic").of([screen("phone/mic-quick").cut(0, 558, 402, 316).id("hold")]),
                part("Switch to AirPods").of([screen("phone/mic-press-pods").cut(0, 558, 402, 316).id("pods")]),
            ]),
        ]),
        section("If the mic disconnects").id("missing").of([
            says("Keep the saved choice. On the next tap, ask for a replacement before recording. Cancel keeps the choice and the draft."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Tap the mic to dictate").of([screen("phone/mic-replace").cut(0, 558, 402, 316).id("replace")]),
                part("Check the saved choice").of([screen("phone/mic-missing-settings").cut(0, 109, 402, 316).id("disconnected")]),
            ]),
        ]),
    ])
}
