// A hub installed as a service updates itself once nobody is using it, and its General page turns that off.
use board::prelude::*;

pub fn hub_updates_itself() -> Board {
    board("A hub that updates itself").status(Status::ReadyForReview).of([
        says("A hub installed as a service updates itself once a newer release is out and nobody is using the app or a command with it. Agents at work keep going. The app connects again by itself, and shows nothing about the update."),
        section("Turn it off").id("switch").of([
            says("Choose the hub, open Settings, and open General under Hub settings. Update automatically is the last switch, and starts on. It shows only for a hub installed as a service, since the app updates the hub it starts, and leaves alone a hub you run yourself."),
            screen("settings-hub-general").built("updates-itself").window().id("hub-general"),
        ]),
        section("While you're using it").id("waiting").of([
            says("A hub that finds a release while you work waits. The card at the bottom of the sidebar says so, as it does for a hub that doesn't update itself, and Update hub updates it at once."),
            screen("hub-update-ready").window().id("ready"),
        ]),
    ])
}
