#![cfg(test)]

use client_core::fake_hub::{self, HubBuild, World};
use desktop::app::{Agents, Updating};
use gpui_kit::TestAppContext;
use look::Region;
use protocol::model::SessionStatus;

use crate::support::{FakeHub, Ui, open_on_the_world};

/// The card's words are `ready_words`', in its unit test.
#[spec_link::spec(
    "updates/update-card.md",
    "once-an-update-is-downloaded-the-card-says-update-ready-and-restart-to-update-installs-it"
)]
#[gpui_kit::test]
fn a_downloaded_update_offers_to_restart_and_what_s_new_opens_nothing_yet(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_the_world(cx, World::default());

    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));

    assert!(ui.shows_label("restart-to-update", "Restart to update"));
    ui.click("whats-new");
    assert_eq!(ui.cx.opened_url(), None, "there's no page of what a version changes yet");
}

/// A hub on the version before the app's, which the app started, with an agent at work on it, so the update waits.
fn finishing(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Running, Vec::new());
    world.hub = Some(HubBuild { version: "0.9.0", number: fake_hub::BUILD_NUMBER - 1, on_demand: true });
    open_on_the_world(cx, world)
}

/// The card's words are `finishing_words`', in its unit test.
#[spec_link::spec(
    "updates/update-card.md",
    "a-hub-from-a-release-whose-agents-stop-when-it-restarts-waits-for-them-to-finish"
)]
#[gpui_kit::test]
fn an_update_finishing_waits_on_the_agent_at_work_and_offers_to_restart_now(cx: &mut TestAppContext) {
    let (_fake, mut ui) = finishing(cx);

    ui.wait("the card", |ui| ui.has("finish-update"));

    let one = Agents { working: 1, waiting_on_you: 0 };
    assert!(matches!(ui.build_line().update, Some(Updating::Finishing { agents, .. }) if agents == one));
    assert!(ui.shows_label("finish-update", "Restart now"));
}

/// Its heading's words are `Details::heading`'s, in its unit test.
#[spec_link::spec(
    "updates/update-card.md",
    "the-info-icon-in-the-card-s-corner-says-which-versions-the-update-is-between"
)]
#[gpui_kit::test]
fn resting_on_the_info_mark_shows_the_update_s_details(cx: &mut TestAppContext) {
    let (_fake, mut ui) = finishing(cx);
    ui.wait("the card", |ui| ui.has("finish-update"));
    assert!(!ui.visible(Region::UpdateDetails.id()), "the details show only once the pointer rests on the mark");

    ui.hover("update-details");
    ui.wait_out_a_tooltip();

    assert!(ui.visible(Region::UpdateDetails.id()));
}

/// Every merge publishes an update, so it says what it has to in the sidebar, with nothing in front of the window.
#[spec_link::spec("updates.md", "nothing-about-updating-opens-a-dialog-of-the-system-s-or-a-notification")]
#[gpui_kit::test]
fn an_update_says_everything_in_the_sidebar_with_no_dialog_or_notification(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_the_world(cx, World::default());
    let problem = desktop::updates::Problem { kind: desktop::updates::Kind::Unreachable, detail: String::new() };

    ui.cx.update(desktop::updates::show_checking);
    ui.cx.update(|cx| desktop::updates::show_problem(problem, cx));
    ui.cx.update(desktop::updates::show_up_to_date);
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    ui.frame();

    assert!(ui.has("update-card"));
    assert!(ui.asked().is_none(), "no dialog of the app's");
    assert!(!ui.cx.has_pending_prompt(), "no dialog of the system's");
    assert!(ui.cx.shown_system_notifications().is_empty(), "no notification");
}
