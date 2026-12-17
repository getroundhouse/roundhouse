// The same status can appear under a setting or on its own in a popup.
use board::prelude::*;

pub fn status_messages() -> Board {
    board("Status messages").status(Status::Ready).of([
        says("A message under a setting needs to stay with that setting. In a popup dedicated to the message, the popup already groups everything inside."),
        section("Inside a popup or sheet").id("progress").of([
            says("Let the icon, message and progress bar share the background. Align them with the rest of the content. Keep space before the explanation."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                screen("dictation-not-ready").window().id("popup"),
                screen("phone/dictation-downloading").id("downloading"),
                screen("phone/dictation-waiting").id("waiting"),
            ]),
        ]),
        section("Under a setting").id("settings").of([
            says("Keep the inset fill. On a computer, blend the panel border over that fill. On a phone, the fill alone separates the message from the page."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                screen("settings-dictation-downloading").window().id("progress-setting"),
                screen("settings-dictation-failed").window().id("retry"),
                screen("phone/settings").id("phone-settings"),
            ]),
        ]),
        section("Inside a dialog").id("pairing").of([
            says("The hub preview and paired device each use the same inset and soft border as a status under a setting. The field for the link keeps its control edge."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([screen("connect-hub").window().id("hub"), screen("pair-device-paired").window().id("device")]),
        ]),
    ])
}
