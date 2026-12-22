// The desktop window while the app or its hub restarts.
use board::prelude::*;

fn updating() -> Part {
    section("While Studio restarts").id("restart").of([
        says("Keep the chat, scroll position, focus and draft. You can keep typing. Until the workspace catches up, disable Send and ignore Enter to send. Reconnecting never sends the draft."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Keep the update in the sidebar").width(1320).of([
                says("Keep “Updating” beside Studio. Show “Reconnecting” on the card as soon as the connection drops. Give Studio 30 seconds to answer before warning."),
                scene("studio-restarting").id("quiet"),
            ]),
            part("When the sidebar is hidden").width(1320).of([
                says("Leave the sidebar hidden. Name Studio in the strip because the hub menu is out of sight. Opening the sidebar moves progress back to the card."),
                scene("studio-restarting-hidden").id("hidden"),
            ]),
        ]),
    ])
}

fn recovery() -> Part {
    section("When the connection drops").id("recovery").of([
        says("If a workspace, Home or Settings is open, keep the page in place. Leave each sidebar open or closed as the person had it."),
        says("Only call it an update if this app is restarting the hub or the hub reported the update. A retry alone says nothing about why the connection went away."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The cause is unknown")
                .width(1320)
                .of([says("If the app missed the start of the update, say Reconnecting."), scene("studio-reconnecting").id("unknown")]),
            part("The cause is unknown and the sidebar is hidden").width(1320).of([
                says("Use the same strip without attributing the interruption to an update."),
                scene("studio-reconnecting-hidden").id("hidden-unknown"),
            ]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Studio still hasn’t answered").width(1320).of([
                says("If Studio is still unreachable 30 seconds after the connection drops, show “Offline” and a warning. Retries never reset the timer."),
                scene("studio-offline").id("slow"),
            ]),
            part("While Roundhouse retries").width(1320).of([
                says("Keep retrying automatically. “Try again” skips the wait before the next attempt. Even after several minutes, keep the workspace open and the draft editable. Send stays disabled."),
                says("If Studio is sending records at 30 seconds, let it finish. If it drops out again before the workspace catches up, show the warning. Once shown, keep it until the workspace is current."),
                says("Show problems that need action, such as revoked access or incompatible versions, immediately."),
            ]),
        ]),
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
