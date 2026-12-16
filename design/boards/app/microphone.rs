use board::prelude::*;

pub fn microphone() -> Board {
    board("Choose a microphone").status(Status::Ready).of([
        says("Choose once for Roundhouse on this computer. The same microphone works across chats and in other apps when you dictate with Roundhouse."),
        section("Settings › Voice").id("voice").of([
            says("System default follows the computer. Choose the laptop microphone by name to keep using it when headphones connect."),
            part("Follow the system").of([screen("settings-dictation-ready").id("default")]),
            part("See which mic the system uses").of([screen("microphone-menu").cut(516, 194, 804, 236).id("menu")]),
            part("Use the laptop mic with headphones").of([screen("microphone-selected").cut(516, 194, 804, 112).id("selected")]),
        ]),
        section("From the composer").id("composer").of([
            says("Right-click the microphone to choose without recording or leaving the draft. A click still starts dictation. Both menus change the microphone for the next recording."),
            part("Keep the existing Dictate tooltip").of([screen("microphone-hover").id("hover")]),
            part("Keep the same choice as Settings").of([screen("microphone-composer-selected").id("pinned")]),
            part("Follow the system").of([screen("microphone-composer").id("quick")]),
        ]),
        section("If the microphone disconnects").id("missing").of([
            says("Keep the selection and ask the person to reconnect the microphone or choose another one before recording."),
            part("Click the microphone in the composer").of([screen("microphone-reconnect").id("reconnect")]),
            part("Reconnect or choose another").of([screen("microphone-disconnected").cut(516, 194, 804, 174).id("disconnected")]),
        ]),
    ])
}
