//! What the item shows, from the app's views of its hubs, and what each of its entries does. This machine's hub is the
//! view of it that the app always keeps, whichever hub the window shows, and its status is read on that view's own
//! connection, so reading it starts no hub, and counts no client but the app.

use gpui_kit::App;
use protocol::client::{HubStart, HubStatus};

use super::entries::{Choice, Heard, Hub, Managed, Paired, ServiceUpdate, ThisMac, entries};
use super::keeping;
use crate::app::{AppView, Linking, Updating, hubs};

pub(super) fn heard(heard: Heard, cx: &mut App) {
    match heard {
        Heard::Opening => read_and_show(cx),
        Heard::Chose(choice) => chose(choice, cx),
    }
}

/// Shows what the app knows as the menu opens, then reads this machine's hub's status and shows that, which changes
/// the menu while it's open, or opens it, on Windows. The status read last time goes as it opens, so what's chosen in
/// it acts on this one's, or on none while the hub hasn't answered.
fn read_and_show(cx: &mut App) {
    keeping::reading(cx);
    show(cx);
    let Some(local) = hubs::local_view(cx) else {
        keeping::read(None, cx);
        return show(cx);
    };
    local.update(cx, |view, cx| {
        view.read_the_hub(cx, |_, status, cx| {
            // Once the view is no longer being updated, since what's shown is read from it.
            cx.defer(move |cx| {
                keeping::read(status, cx);
                show(cx);
            });
        });
    });
}

/// Has the item show how the hubs stand now.
pub(super) fn show(cx: &mut App) {
    let (this_mac, paired) = (this_mac(cx), paired(cx));
    keeping::show(entries(&this_mac, paired.as_ref()), cx);
}

fn this_mac(cx: &App) -> ThisMac {
    let Some(local) = hubs::local_view(cx) else { return ThisMac::Connecting };
    let view = local.read(cx);
    match view.linking() {
        Linking::Ready => keeping::status(cx).map_or(ThisMac::Unread, |status| running(status, view, cx)),
        Linking::Connecting => ThisMac::Connecting,
        Linking::AcrossABreak(status) => running(status, view, cx),
        Linking::Stopped(stopped) => ThisMac::Stopped(*stopped),
        Linking::Failed(_) => ThisMac::NotRunning,
    }
}

/// What `status` says of this machine's hub, with the update a service found as the card over the build line says it.
fn running(status: &HubStatus, view: &AppView, cx: &App) -> ThisMac {
    let (agents, other_clients) = (status.running_sessions, status.clients.saturating_sub(1));
    let hub = Hub { version: status.hub_version.clone(), agents, other_clients };
    let managed = match status.start() {
        HubStart::OnDemand => Managed::App,
        HubStart::AsService => Managed::Service(service_update(view.build_line(cx).update)),
        HubStart::ByHand => Managed::ByHand,
    };
    ThisMac::Running { hub, managed }
}

fn service_update(update: Option<Updating>) -> Option<ServiceUpdate> {
    match update? {
        Updating::Hub { next, updating: false, .. } => Some(ServiceUpdate::Offered(next)),
        Updating::Hub { next, updating: true, .. } => Some(ServiceUpdate::Updating(next)),
        Updating::Ready { .. } | Updating::Finishing { .. } => None,
    }
}

/// The paired hub the window shows, if it shows one.
fn paired(cx: &App) -> Option<Paired> {
    let view = hubs::shown_view(cx)?;
    let view = view.read(cx);
    let remote = view.hub.remote.as_ref()?;
    let state = match view.linking() {
        Linking::Ready => "Connected",
        Linking::Connecting => "Connecting…",
        Linking::Failed(failure) => failure.switcher_label(),
        Linking::AcrossABreak(_) => "Update required",
        Linking::Stopped(_) => "Stopped",
    };
    let (version, agents) = (view.hub_version(), view.agents_at_work());
    Some(Paired { name: remote.name().to_string(), state, version, agents })
}

/// Does what `choice` says to this machine's hub, through the view the app keeps of it.
fn chose(choice: Choice, cx: &mut App) {
    let Some(local) = hubs::local_view(cx) else {
        if choice == Choice::Quit {
            cx.quit();
        }
        return;
    };
    match choice {
        Choice::Open => keeping::come_back(cx),
        Choice::Start => local.update(cx, AppView::start_this_hub),
        Choice::Stop => local.update(cx, AppView::stop_this_hub),
        Choice::Restart => local.update(cx, AppView::restart_this_hub),
        Choice::Update => local.update(cx, AppView::update_hub),
        // With the status the menu read as it opened, rather than reading it again, so a hub that doesn't answer can't
        // keep the app from quitting. With none, there's no hub to offer to stop, and stopping one checks it's still
        // the one that was read.
        Choice::Quit => {
            let hub = keeping::status(cx).filter(|status| status.start() == HubStart::OnDemand).cloned();
            crate::app::quit_for_good(hub, cx);
        }
    }
}
