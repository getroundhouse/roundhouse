// Show the warning before a quit or restart while an agent is working.
use board::prelude::*;

fn quitting() -> Part {
    section("Quit Roundhouse from the menu bar").id("quitting").of([
        says("When Roundhouse started this Mac’s hub, offer to stop it in the same Quit dialog whether background activity is allowed or off. Leave the box unchecked each time."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Allowed").width(1324).of([
                says("Quit leaves the hub running. Return still quits when there’s nothing to lose."),
                scene("quit-menu-allowed").window().id("menu-allowed"),
            ]),
            part("Off").width(1324).of([
                says("Quit tries to leave the hub running, but macOS may stop the agents. Offer Open System Settings."),
                scene("quit-menu-off").window().id("menu-quit"),
            ]),
            part("Stop the hub in either case").width(1324).of([
                says("Checking the box changes the button to Stop Hub and Quit. Only clicking it stops the hub."),
                scene("quit-menu-stop").window().id("stop-quit"),
            ]),
        ]),
        says("Cancel and Escape leave the app running. So does Return when quitting could interrupt work. Open System Settings cancels the quit or restart. Coming back never resumes it automatically."),
    ])
}

fn other_exits() -> Part {
    section("Other ways to quit or update").id("leaving").of([
        says("Warn only when background activity is off and the app would exit. Skip the warning when closing the window or pressing ⌘Q leaves Roundhouse in the menu bar. Roundhouse can’t pause a quit that macOS starts, such as one from the Dock."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Keep running in the menu bar is off").width(1324).of([
                says("Ask when Quit or closing the window would exit the app. If quitting also installs an update, ask only about quitting."),
                scene("quit-background-off").window().id("quit"),
            ]),
            part("Restart to update").width(1324).of([
                says("Keep any warning about unsaved work in the same question. Restart to update goes ahead despite the risk."),
                scene("update-background-off").window().id("update"),
            ]),
        ]),
    ])
}

pub fn background_activity() -> Board {
    board("Running in the background on a Mac").status(Status::Ready).of([
        says("When background activity is off, warn before Roundhouse quits or restarts to update."),
        quitting(),
        other_exits(),
        section("While the switch is off").id("behavior").of([
            says("Open System Settings takes you to General → Login Items & Extensions. Turning on Roundhouse under Background App Activity clears the warning and shows Allowed without restarting."),
            says("The guide says agents keep working when you quit. Quitting with the switch off stopped work in stand-in apps. The warning says “may stop” until someone checks quitting and updating Roundhouse itself."),
        ]),
        section("Settings → Hub settings → Permissions").id("permissions").of([
            says("Show the second sentence when you can stop the hub from the menu bar. Otherwise, keep just the first sentence. Show Open System Settings only when the switch is off."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Off").of([scene("settings-hub-permissions").window().id("off")]),
                part("Allowed").of([scene("settings-hub-permissions-allowed").window().id("allowed")]),
            ]),
        ]),
    ])
}
