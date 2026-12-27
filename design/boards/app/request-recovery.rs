// A failed model request and the menu on its Retry button.
use board::prelude::*;
use client_transcript::on_boards::Recovery;

fn sample(id: &'static str, width: u16, state: Recovery) -> Part {
    stack()
        .width(width)
        .id(id)
        .pad(Space::Large)
        .fill(Color::pane())
        .ink(Color::text())
        .of([reuse(id, frame("card", client_transcript::on_boards::request_failure(state, look::shown_menu)))])
}

fn phone(_: Combination, _: Width) -> Part {
    across()
        .gap(Space::XLarge)
        .align(Align::Start)
        .of([sample("touch", 390, Recovery::Open), sample("suggestion", 390, Recovery::UnsupportedInput)])
}

pub fn request_recovery() -> Board {
    board("Rebuilt context after a failed request").status(Status::Ready).of([
        says("Keep Retry one click away. The arrow rebuilds the agent’s context from the chat, in the same tab."),
        section("On the failed request").id("retry").of([
            says("Show the arrow wherever Retry appears. Keep the agent’s error in full, even when it wraps."),
            part("Retry in the current conversation").of([sample("closed", 880, Recovery::Closed)]),
            part("Open the menu").of([sample("open", 880, Recovery::Open)]),
            part("When the service rejects an unsupported input item").of([sample("hint", 880, Recovery::UnsupportedInput)]),
            says("The service gives the same explanation in all three examples. Only the last has the error code and parameter that tell us it rejected an input item. Suggest a restart even on the first try."),
        ]),
        section("On a phone").id("phone").of([each([Combination::PHONE]).down([Width::Compact]).draws(phone)]),
        section("After restarting").id("after").of([
            says("Both retries send “Continue” once, immediately. Rebuild context and retry starts a new conversation from the chat’s exchanges, with the same agent, account and settings. Keep the tab and draft."),
            says("The latest error stays in the transcript. Its controls disappear and a line marks where the new conversation starts."),
            sample("restarted", 880, Recovery::Restarted),
        ]),
        section("In the shared transcript card").id("shared").of([
            says("The app puts Retry at the bottom right. The shared card puts it beside the heading."),
            sample("heading", 616, Recovery::BesideHeading),
        ]),
    ])
}
