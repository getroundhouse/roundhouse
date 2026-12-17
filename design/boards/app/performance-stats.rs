// The floating card on the desktop and iPhone.
use board::prelude::*;
use client_ui::on_boards::{RouteSample, StatsArea, StatsTime};

fn popover(id: &'static str, area: StatsArea, time: StatsTime) -> Part {
    frame(id, client_ui::on_boards::performance_stats(area, time))
}

fn compact_summary(_: Combination, _: Width) -> Part {
    stack().width(375).pad_x(Space::Medium).of([popover("summary", StatsArea::Overview, StatsTime::Live)])
}

fn overview() -> Part {
    section("Overview").id("overview").of([
        says("Check CPU, memory and transfer rates together. CPU and memory measure Roundhouse on this device. Download and upload measure traffic with the selected hub."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Desktop").of([popover("live", StatsArea::Overview, StatsTime::Live)]),
            each([Combination::PHONE]).down([Width::Compact]).draws(compact_summary),
        ]),
        says("Open a graph by choosing its row. The fifth icon opens Hub connection. Hover over an icon for its name. Click × to close the card."),
    ])
}

fn paused() -> Part {
    section("Inspect a moment").id("paused-overview").of([
        says("Pause holds the five seconds on screen. The time beside Resume matches the marked point in each graph. CPU and memory keep their readings from when you paused. Resume brings every view back to live readings."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Paused at the spike").of([popover("paused", StatsArea::Overview, StatsTime::Paused)]),
            part("Connection at that moment").of([path("paused-route", RouteSample::Relayed)]),
        ]),
    ])
}

fn inspecting() -> Part {
    section("One moment across three views").id("focus").of([
        says("Switch views to compare the late frame with the round-trip time to the selected hub and the slowest request. The selected time stays put."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            popover("inspect-frames", StatsArea::Frames, StatsTime::Paused),
            popover("inspect-network", StatsArea::Network, StatsTime::Paused),
            popover("inspect-requests", StatsArea::Requests, StatsTime::Paused),
        ]),
        says("Variation is the average absolute change between successive RTT estimates. TX loss is the share of packets the app sent that the transport marked lost. Reconnects count from when the card opened.").width(1024),
        says("Each bar in Requests shows how long a completed request took. First byte measures the wait after leaving the queue. The request percentile and TX loss cover the whole graph.").width(1024),
    ])
}

fn from_settings(_: Combination, _: Width) -> Part {
    across()
        .align(Align::Start)
        .gap(Space::XXLarge)
        .of([screen("phone/workspaces").id("gear").ring(268, 62, 44, 44), screen("phone/settings").id("show-stats")])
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

fn path(id: &'static str, route: RouteSample) -> Part {
    frame(id, client_ui::on_boards::connection(route))
}

fn phone_switch(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        part("Paused before the switch").of([stack().width(375).pad_x(Space::Medium).of([path("before-switch", RouteSample::Relayed)])]),
        part("Live after the switch").of([stack().width(375).pad_x(Space::Medium).of([path("after-switch", RouteSample::Direct)])]),
    ])
}

fn backups() -> Part {
    section("Which paths can this device use?").id("latest").of([
        says("In use marks the path sending data. Available means Roundhouse can try to open a path. Standby means it’s already open. Compare the Wi-Fi row on the two Macs."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Peer-to-peer Wi-Fi available").of([path("desktop-route", RouteSample::Direct)]),
            part("Both backups open").of([path("peer-standby", RouteSample::PeerStandby)]),
        ]),
    ])
}

fn connection() -> Part {
    section("Which route carried a slow request?").id("connection").of([
        says("Pause Network at the spike and open Hub connection. The line under the title names the hub and tells you whether you’re connected directly or via relay. Resume to see direct IP take over. The relay stays open as a backup."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Traffic at the spike").of([popover("traffic", StatsArea::Network, StatsTime::Paused)]),
            part("Connection at the spike").of([path("at-spike", RouteSample::Relayed)]),
            part("Live again").of([path("after-switch", RouteSample::Direct)]),
        ]),
        says("Recent changes shows the newest event first and stops at the selected time. Finding an address alone says nothing about which path is in use. Show a permission hint when local network access prevents the app from looking for an unreachable hub."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Local hub").of([path("local", RouteSample::OnThisComputer)]),
            part("Linux to Linux").of([path("shared-network", RouteSample::SharedNetwork)]),
            part("Local access denied").of([path("denied", RouteSample::Denied)]),
        ]),
    ])
}

fn interrupted(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        part("Looking for a new path").of([stack().width(375).pad_x(Space::Medium).of([path("looking", RouteSample::Retrying)])]),
        part("A new connection").of([stack().width(375).pad_x(Space::Medium).of([path("reconnected", RouteSample::Nearby)])]),
    ])
}

fn reconnect(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        part("The shared network drops").of([stack().width(402).of([screen("phone/chat"), stack().width(378).at(12, 346).of([path("retry", RouteSample::Retrying)])])]),
        part("The phone reconnects nearby").of([stack().width(402).of([screen("phone/chat"), stack().width(378).at(12, 346).of([path("nearby", RouteSample::Nearby)])])]),
        part("A custom relay on a narrow phone").of([stack().width(375).pad_x(Space::Medium).of([path("long-relay", RouteSample::CustomRelay)])]),
    ])
}

pub fn performance_stats() -> Board {
    board("Performance Stats").status(Status::Ready).of([
        overview(),
        paused(),
        inspecting(),
        backups(),
        connection(),
        section("A switch without a reconnect").id("phone-switch").of([
            says("Each path keeps its row. The highlight moves from Relay to Direct IP. The relay stays open on standby and the reconnect count stays at zero."),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone_switch),
        ]),
        section("A drop and a new connection").id("interrupted").of([
            says("With no path in use, nothing is highlighted. Connecting marks an attempt in progress. Only a confirmed failure gets the Unreachable label."),
            each([Combination::PHONE]).down([Width::Compact]).draws(interrupted),
        ]),
        section("Reconnecting without a shared network").id("fallback").of([
            says("While reconnecting, no path is in use. The last two changes distinguish a new connection from a switch on an open connection. Reconnects count from when the card opened."),
            each([Combination::PHONE]).down([Width::Compact]).draws(reconnect),
        ]),
        section("Opening the card on iPhone").id("phone-settings").of([
            says("Tap the gear in the workspace list. Under Developer, tap Show Performance Stats. Settings closes and the live overview opens over the workspace list. The card stays open when you enter a chat."),
            each([Combination::PHONE]).down([Width::Compact]).draws(from_settings),
        ]),
        section("Showing and hiding stats without leaving the chat").id("phone-shortcut").of([
            says("Double-tap with four fingers anywhere in Roundhouse to open the live overview. Repeat the gesture to close the card. Neither tap activates a button or link beneath your fingers."),
            each([Combination::PHONE]).down([Width::Compact]).draws(shortcut),
        ]),
        section("In a chat on iPhone").id("phone").of([
            says("The live overview sits above the message field with 12 points on each side. Tap × below the five icons to close the card. The controls are 44 points tall."),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone),
        ]),
    ])
}
