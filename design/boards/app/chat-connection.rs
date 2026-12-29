// The hub is reachable but one open chat has stopped receiving updates.
use board::prelude::*;
use client_transcript::on_boards::{ChatTab, FirstRead};

fn tabs(id: &'static str, state: ChatTab) -> Part {
    frame(id, client_transcript::on_boards::connection_tabs(state, Lucide::RotateCcwClock))
}

fn detail(id: &'static str, state: ChatTab) -> Part {
    holder(id, client_transcript::on_boards::connection_view(state)).of([scene("conversation").cut(290, 40, 598, 236)])
}

fn compact(id: &'static str, state: ChatTab) -> Part {
    stack().width(360).fill(Color::pane()).ink(Color::text()).of([tabs(id, state)])
}

fn first(id: &'static str, state: FirstRead) -> Part {
    stack()
        .width(360)
        .height(218)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame(id, client_transcript::on_boards::first_read(state))])
}

fn warning(id: &'static str, waiting: bool) -> Part {
    frame(id, client_transcript::chat_disconnected(waiting, None))
}

fn phone(_: Combination, _: Width) -> Part {
    stack().id("header-phone").width(402).height(902).fill(Color::pane()).ink(Color::text()).of([
        scene("phone/chat-steering").cut(0, 0, 402, 106),
        stack()
            .at(0, 106)
            .width(402)
            .fill(Color::pane())
            .of([warning("phone-top", false), scene("phone/chat-steering").cut(0, 106, 402, 561)]),
        stack().at(0, 707).width(402).of([scene("phone/chat-steering").cut(0, 707, 402, 167)]),
    ])
}

fn phone_waiting(_: Combination, _: Width) -> Part {
    stack().width(402).fill(Color::pane()).ink(Color::text()).of([warning("waiting", true)])
}

pub fn chat_connection() -> Board {
    board("When one chat disconnects").status(Status::Ready).of([
        says("When the hub is reachable but a chat stops updating, retry after one, two and four seconds before showing a warning."),
        section("On the affected tab").id("header").of([
            says("If there are messages to read, keep the chat in place and put the warning on its tab."),
            says("Click the triangle or focus it and press Return to open the popover. Escape returns focus to the triangle."),
            across().align(Align::Start).gap(Space::XLarge).of([
                part("While reading").of([holder("header-desktop", client_transcript::on_boards::connection_view(ChatTab::Disconnected)).of([scene("conversation").cut(290, 0, 598, 860)])]),
                stack().gap(Space::XLarge).of([
                    part("Open the warning").id("details").of([detail("retry", ChatTab::Open)]),
                    part("Retry once and wait").id("pending").of([detail("retrying", ChatTab::Retrying)]),
                    part("Caught up").id("recovered").of([detail("caught-up", ChatTab::CaughtUp)]),
                ]),
            ]),
            says("Retry reads this chat again. Accept one press until it catches up or offers Retry again. Keep the draft, files and reading position."),
            says("Close the popover and remove the warning on catch-up. If focus was inside, return it to the tab."),
        ]),
        section("When the tabs overflow").id("crowded").of([
            says("Shorten the title first. Keep the cache clock, warning and Close in separate places. Leave the warning visible when the pointer moves away."),
            says("Reveal the warning when it appears on the selected tab, when you return to that tab or when the warning takes keyboard focus. Let the tabs scroll freely between those moments."),
            across().align(Align::Start).gap(Space::XLarge).of([
                part("A long title and a cache clock").of([compact("clock", ChatTab::Crowded)]),
                part("Pointer over the tab").of([compact("close", ChatTab::Hovered)]),
                part("Open at the edge").of([stack().width(360).height(192).fill(Color::pane()).ink(Color::text()).of([
                    compact("edge", ChatTab::CrowdedOpen),
                    stack().at(12, 40).width(296).of([frame("small-popover", client_transcript::on_boards::connection_popover(false))]),
                ])]),
                part("One tab at 240 pt").of([stack().width(240).height(242).fill(Color::pane()).ink(Color::text()).of([
                    tabs("single", ChatTab::Open),
                    stack().at(12, 40).width(216).of([frame("tight-popover", client_transcript::on_boards::connection_popover(false))]),
                ])]),
            ]),
        ]),
        section("Before messages load").id("first-window").of([
            says("When the chat has no history to show, put Retry where the first event would go. Leave the tab clear."),
            says("Once creation succeeds and retries run out, finish the lift and any file read or dictation, then open the real chat with the next draft intact."),
            says("Confirm a first prompt only when the hub acknowledged words or files for this exact chat. Keep setup controls independent."),
            across().align(Align::Start).gap(Space::XLarge).of([
                part("No confirmation").of([first("unknown", FirstRead::Unconfirmed)]),
                part("First prompt saved").of([first("saved", FirstRead::Saved)]),
                part("Reading again").of([first("reading", FirstRead::Retrying)]),
                part("The prompt arrives once").of([first("loaded", FirstRead::Loaded)]),
            ]),
            says("Retry reads the existing chat. It never creates another workspace or resends a prompt."),
        ]),
        section("Under the title on a phone").id("phone").of([
            says("Keep the last reply and the draft in place. Retry reconnects the chat without sending anything or restarting the agent."),
            across().align(Align::Start).gap(Space::XLarge).of([
                each([Combination::PHONE]).down([Width::Compact]).draws(phone),
                part("Retrying").of([each([Combination::PHONE]).down([Width::Compact]).draws(phone_waiting)]),
            ]),
        ]),
    ])
}
