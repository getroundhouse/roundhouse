// The floating card on the desktop and iPhone.
use board::prelude::*;
use client_ui::on_boards::{RelayUse, StatsArea, StatsTime};

fn popover(id: &'static str, area: StatsArea, time: StatsTime) -> Part {
    frame(id, client_ui::on_boards::performance_stats(area, time))
}

fn overview() -> Part {
    section("From live readings to a moment").id("overview").of([
        says("The three graphs cover the same five seconds. Open a row to see its graph in detail, or use the icons on the left. Hover over an icon for its name. Click × below the icons to close the card."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Live").of([popover("live", StatsArea::Overview, StatsTime::Live)]),
            part("Paused at the spike").of([popover("paused", StatsArea::Overview, StatsTime::Paused)]),
        ]),
        says("Pause holds the five seconds on screen. The time beside Resume matches the marked point in each graph. Resume brings every view back to live readings."),
    ])
}

fn inspecting() -> Part {
    section("One moment across three views").id("focus").of([
        says("Switch views to compare the late frame with the round-trip time to the selected hub and the slowest request. The selected time stays put. CPU and memory refer to the app on the device showing the card."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            popover("inspect-frames", StatsArea::Frames, StatsTime::Paused),
            popover("inspect-network", StatsArea::Network, StatsTime::Paused),
            popover("inspect-requests", StatsArea::Requests, StatsTime::Paused),
        ]),
        says("Variation is the average absolute change between successive RTT estimates. TX loss is the share of packets the app sent that the transport marked lost. Reconnects count from when the card opened.").width(1024),
        says("Each bar in Requests shows how long a completed request took. First byte measures the wait after leaving the queue. The request percentile and TX loss cover the whole graph.").width(1024),
    ])
}

fn tap(usage: RelayUse) -> Part {
    stack().width(375).pad_x(Space::Medium).gap(Space::XXLarge).of([
        part("Before tapping Relay").of([frame("closed", client_ui::on_boards::network_relay(usage, false))]),
        part("After tapping Relay").of([frame("open", client_ui::on_boards::network_relay(usage, true))]),
    ])
}

fn tapping(_: Combination, _: Width) -> Part {
    stack()
        .gap(Space::XXLarge)
        .of([reuse("direct", tap(RelayUse::Backup).id("tap")), reuse("relayed", tap(RelayUse::Active).id("tap"))])
}

fn hovering(usage: RelayUse) -> Part {
    stack().gap(Space::XXLarge).of([
        part("Before hovering").of([frame("idle", client_ui::on_boards::network_relay(usage, false))]),
        part("Hover over Relay").of([frame("tooltip", client_ui::on_boards::relay_hover(usage, look::shown_tooltip))]),
    ])
}

fn relay() -> Part {
    section("Identifying the relay").id("relay").of([
        says("When Relay appears beside Direct, the relay is a backup. When Relay starts the row, it carries traffic. Pause keeps the relay from the selected moment. Without an open relay path, the row shows only the route and reconnect count."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            each([Combination::PHONE]).down([Width::Compact]).draws(tapping),
            reuse("direct", hovering(RelayUse::Backup).id("hover")),
            reuse("relayed", hovering(RelayUse::Active).id("hover")),
        ]),
    ])
}

fn from_settings(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        screen("phone/workspaces").id("gear").ring(268, 62, 44, 44),
        stack().width(402).of([
            screen("phone/settings"),
            stack().width(370).at(16, 480).of([frame("show-stats", client_ui::on_boards::performance_setting())]),
        ]),
    ])
}

fn shortcut(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        part("In a chat").of([screen("phone/chat").id("before-shortcut")]),
        part("After a four-finger double tap").of([stack().width(402).of([
            screen("phone/chat"),
            stack().width(378).at(12, 370).of([popover("from-shortcut", StatsArea::Overview, StatsTime::Live)]),
        ])]),
    ])
}

fn phone(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        stack()
            .width(402)
            .of([screen("phone/chat"), stack().width(378).at(12, 370).of([popover("chat-stats", StatsArea::Network, StatsTime::Paused)])]),
        part("Overview on a 375-point phone").of([stack().width(375).pad_x(Space::Medium).gap(Space::XLarge).of([
            popover("phone-live", StatsArea::Overview, StatsTime::Live),
            popover("phone-paused", StatsArea::Overview, StatsTime::Paused),
        ])]),
        part("The same moment on a 375-point phone").of([stack().width(375).pad_x(Space::Medium).gap(Space::XLarge).of([
            popover("phone-frames", StatsArea::Frames, StatsTime::Paused),
            popover("phone-network", StatsArea::Network, StatsTime::Paused),
            popover("phone-requests", StatsArea::Requests, StatsTime::Paused),
        ])]),
    ])
}

pub fn performance_stats() -> Board {
    board("Performance Stats").status(Status::ReadyForReview).of([
        decided(
            "2026-12-14",
            "A · Vertical icons keep each view one click away without moving the time controls. The overview rows also open their graphs.",
        )
        .name("Q1 · Navigation"),
        decided(
            "2026-12-14",
            "B · Smaller readings leave more of the conversation visible. The header, controls and footer stay at phone size.",
        )
        .name("Q2 · Text size on iPhone"),
        decided(
            "2026-12-14",
            "Show Performance Stats in Settings and describe the four-finger double tap there. The gesture opens and closes the card. The chat menu stays focused on chats.",
        )
        .name("Q3 · Opening the card on iPhone"),
        decided(
            "2026-12-15",
            "At 408 points the card leaves 12 points on either side in the usual 432-point right sidebar. The graphs get the extra room. The card keeps its width when the sidebar changes.",
        )
        .name("Q4 · Desktop width"),
        decided(
            "2026-12-15",
            "C · The region fits beside the route. Tap Relay on iPhone or hover over it on desktop to see the full hostname. Custom relays show their hostname in place of a region.",
        )
        .name("Q5 · Relay name"),
        overview(),
        inspecting(),
        relay(),
        section("Opening the card on iPhone").id("phone-settings").of([
            says("Tap the gear in the workspace list. Under Developer, tap Show Performance Stats. Settings closes and the live overview opens over the workspace list. The card stays open when you enter a chat."),
            each([Combination::PHONE]).down([Width::Compact]).draws(from_settings),
        ]),
        section("Showing and hiding stats without leaving the chat").id("phone-shortcut").of([
            says("Double-tap with four fingers anywhere in Roundhouse to open the live overview. Repeat the gesture to close the card. Neither tap activates a button or link beneath your fingers."),
            each([Combination::PHONE]).down([Width::Compact]).draws(shortcut),
        ]),
        section("In a chat on iPhone").id("phone").of([
            says("The live overview sits above the message field with 12 points on each side. Tap × below the four icons to close the card. The controls are 44 points tall."),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone),
        ]),
    ])
}
