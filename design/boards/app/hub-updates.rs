// The desktop window while the app or its hub restarts.
use board::prelude::*;
use client_ui::on_boards::HubStatus;

fn updating() -> Part {
    section("Keep the page open").id("restart").of([
        says("Keep the chat, scroll position, focus and draft. Leave Home or Settings open if that’s where the connection dropped. Keep both sidebars as the person left them."),
        says("Let people type. Until the workspace catches up, disable Send and ignore Enter to send. Reconnecting never sends the draft."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Studio is updating").width(1320).of([
                says("Say Updating in the hub switcher only if the app started the update or the hub confirmed it. Show Reconnecting on the update card as soon as the connection drops."),
                scene("studio-restarting").id("quiet"),
            ]),
            part("Studio is back and still updating").width(1320).of([
                says("Some updates change how a hub stores its data, which can take minutes. Say Updating here even if the hub never confirmed the update. In place of Reconnecting, show Studio’s release until some of the update is done."),
                scene("studio-restarted-at-first").id("no-progress"),
            ]),
            part("Studio knows how far it has got").width(1320).of([
                says("Add the percentage, with the lights an app download has."),
                scene("studio-restarted").id("progress"),
            ]),
            part("The cause is unknown").width(1320).of([
                says("Show Reconnecting in the switcher right away. If only one chat has stopped receiving messages, put its warning on that chat instead."),
                scene("studio-reconnecting").id("unknown"),
            ]),
        ]),
    ])
}

fn on_a_phone() -> Part {
    section("On an iPhone").id("phone").of([
        says("Say Updating under the hub’s name, with the percentage once some of the update is done. Keep the workspaces if they’re already open. Otherwise the fan takes the empty space."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Opening the app").of([scene("phone/hub-updating-at-first").id("phone-at-first")]),
            part("Once some is done").of([scene("phone/hub-updating").id("phone-opening")]),
            part("Already open").of([scene("phone/hub-updating-open").id("phone-open")]),
        ]),
    ])
}

fn corner(title: &'static str, status: HubStatus) -> Part {
    part(title).width(360).of([
        stack()
            .width(360)
            .fill(Color::pane())
            .ink(Color::text())
            .of([frame("header", client_ui::on_boards::hub_corner(status, Lucide::ServerOff))]),
        frame("menu", client_ui::on_boards::hub_menu(status, Lucide::QrCode, look::shown_menu)),
    ])
}

fn recovery() -> Part {
    section("When the sidebar is closed").id("recovery").of([
        says("When the hub switcher is out of sight, show its status beside the sidebar toggle on Home and in the workspace. Keep 4 points between those two buttons and 16 before the title or search field. A healthy connection takes no space."),
        says("Use an icon at every width. Name the hub and status in the tooltip and accessible label. Open the same menu from either control. Keep other hubs and their shortcuts available."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            reuse("reconnecting", corner("Reconnecting", HubStatus::Reconnecting)),
            reuse("offline", corner("Offline and push blocked", HubStatus::Offline)),
            reuse("stopped", corner("Local hub stopped", HubStatus::Stopped)),
        ]),
        says("Wait one second before showing the ring for an unexpected disconnect. Show it immediately for a confirmed update. Count from the original loss through retries and sidebar changes."),
        part("The hub is back and still updating")
            .width(1320)
            .of([says("Say how far it has got, once it knows, in the tooltip and the hub menu."), scene("hub-updating-hidden").id("progress-hidden")]),
        says("A hub that says its update is still going isn’t unreachable, however long that takes. Count again from when it stops answering."),
        says("At 30 seconds, if the hub is still unreachable, show Offline in amber. If records are arriving, let them finish. Warn if the connection drops again before the workspace catches up. Keep the warning until the records are current."),
        says("Keep retrying automatically. Try again now skips the wait. Show Stopped immediately for a stopped local hub. Offer Start the hub when the app can start it. Otherwise keep the instructions for starting the service."),
        says("Show problems that need action, such as revoked access or incompatible versions, immediately on the recovery page."),
    ])
}

fn before_a_page_opens() -> Part {
    section("Before a page opens").id("connection").of([
        says("Keep both sidebars hidden while connecting and through recovery. Leave the hub menu in place. Center the message and actions where progress was."),
        says("Show a startup failure, a version conflict, revoked access or an unusable key immediately. Restore the usual layout when a page opens."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Studio still hasn’t answered").width(1320).of([
                says("On reopening, count 30 seconds from the first connection attempt. If Studio is still unreachable, offer “Switch to This Mac” and “Try again”. Keep retrying automatically."),
                scene("studio-unreachable").id("away"),
            ]),
            part("Someone stopped the local hub")
                .width(1320)
                .of([says("Offer “Start the hub” and wait for the person to choose it."), scene("hub-stopped").id("stopped")]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("An update is ready on this Mac").of([scene("app-older-ready").id("update-alone")]),
            part("Studio needs an update").of([scene("hub-older").id("studio-alone")]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The local hub failed to start").of([scene("no-hub").id("failed-alone")]),
            part("This Mac’s key is unavailable").of([scene("no-key").id("key-alone")]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The disk filled up during an update").width(1320).of([
                says("Say why, what to do and that nothing was lost. Trying again carries on from the last step that finished."),
                scene("hub-disk-full").id("disk-full"),
            ]),
            part("The hub is too old for this version")
                .width(1320)
                .of([says("Name the release to go through first."), scene("hub-too-old").id("too-old")]),
        ]),
    ])
}

pub fn hub_updates() -> Board {
    board("Updating a hub").status(Status::Ready).of([
        says("When the app restarts, show progress until the workspace opens. When only the hub restarts, keep the workspace open."),
        section("When the app restarts").id("relaunch").of([
            says("The app saves pending changes and waits for setup scripts and requests before it stops the hub it manages. The new version starts that hub again."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Before the restart").width(1320).of([
                    says("Show the app download in place of the build number. Only offer Restart to update once the app has verified the download. Saved drafts reopen without a question."),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        scene("downloading-update").cut(0, 696, 290, 164),
                        scene("verifying-update").cut(0, 696, 290, 164),
                        scene("update-ready").cut(0, 696, 290, 164),
                    ]),
                ]),
                part("Only if a draft might be lost").width(760).of([
                    says("The app waits up to two seconds for pending saves. In this example the hub never confirms the latest edit to a comment, so the app asks before restarting."),
                    scene("restart-to-update-question").cut(0, 638, 290, 222).id("unconfirmed-save"),
                ]),
            ]),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Restart from the sidebar").width(1320).of([
                    says("Start immediately and keep “Restart to update” pressed for the first 500 ms. If the app is still preparing, replace the button with a ring and bright “Preparing to restart” text, centered in the same space. Keep the card the same size."),
                    scene("restart-preparing").id("preparing-button"),
                ]),
                part("Restart from a connection screen").width(1320).of([
                    says("Keep the center button pressed for the same 500 ms before showing progress inside it. If a draft might be lost, ask here too. Keep both sidebars hidden."),
                    scene("app-older-preparing").id("preparing-center"),
                ]),
            ]),
            part("Restart to update").width(760).of([
                says("Ignore repeat clicks. Close the window as soon as the app can restart, even during the first 500 ms. Show a question about unsaved work or a failure immediately. “Keep working” restores the original action."),
                says("Show the installed version only after a confirmed app update. Say “Starting hub” while the app starts its own hub. Otherwise say “Connecting”. The menu shows which hub is selected."),
                says("Keep the same view through retries. The task ring turns once per WORKING cycle and stays still with Reduce Motion. Skip any step that’s already done, including the entire screen."),
            ]),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("While the local hub starts").width(1320).of([
                    says("Only the ring at the centre of the copper fan moves. This Mac opens the hub menu."),
                    scene("hub-starting").id("fan"),
                ]),
                part("Once the hub answers").width(1320).of([
                    says("Change the status in place while the workspace list loads. Open the last workspace as soon as it’s ready."),
                    scene("hub-loading").id("fan-loading"),
                ]),
            ]),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("While the hub updates its data").width(1320).of([
                    says("Say “Updating hub” once the update has taken a second, so a quick one never flashes by. Keep the fan fully lit and leave out the percentage until some of the update is done, since a step can take minutes and not be able to say how far it is."),
                    scene("hub-updating-at-first").id("fan-updating-at-first"),
                ]),
                part("Once some of the update is done").width(1320).of([
                    says("Add the percentage, and light the fan from left to right as far as the update has got. One percentage covers the whole update and never goes back. If a later step can’t say how far it is, the percentage holds still and the ring keeps turning."),
                    says("If the whole update is a single step that can’t say, open the app without ever showing a percentage."),
                    scene("hub-updating").id("fan-updating"),
                ]),
            ]),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("When the app only knows it’s connecting")
                    .width(1320)
                    .of([says("Updating the app leaves a service or a hub you started yourself alone."), scene("hub-connecting").id("local")]),
                part("The app reopened on Studio").width(1320).of([
                    says("An app update on this Mac leaves Studio alone. Keep Studio selected in the hub menu while the app connects."),
                    scene("studio-connecting").id("opening"),
                ]),
            ]),
        ]),
        section("Update hub on Studio").id("before").of([
            says("When you’re using Studio, its service waits for you to choose Update hub. Keep the workspace usable while Studio downloads and checks the update. If Studio refuses or reports a failure, explain it on the card and let the person try again."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Before you click").width(1320).of([scene("studio-offer").id("offer")]),
                part("While Studio is connected").width(1320).of([scene("studio-updating").id("download")]),
            ]),
            part("When Studio restarts").width(1320).of([
                says("A network failure or an error reading records can interrupt the connection."),
                says("Keep the update visible across both kinds of retry. This includes an update the hub reports after someone starts it from another device or the command line. If the connection drops before the hub confirms a request, use Reconnecting."),
            ]),
        ]),
        updating(),
        on_a_phone(),
        recovery(),
        before_a_page_opens(),
        section("Back to work").id("return").of([
            says("Clear progress as soon as the hub’s records are current. No minimum wait, success dialog or notification. Leave any new text in the composer for the person to send. If the hub reports a failed update, show the reason on its card."),
            says("Leave Home or Settings open if that’s where the update began. If you switch hubs during an update, keep its progress in the hub menu. Reconnecting never switches hubs."),
            says("When a service updates itself while nobody is using it, reconnect quietly. Don’t announce a completed update when someone returns."),
            scene("studio-current").id("ready"),
        ]),
    ])
}
