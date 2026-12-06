#![cfg(test)]

use client_core::fake_hub::{self, HubBuild, World};
use desktop::updates::{Kind, Problem};
use gpui_kit::TestAppContext;
use look::Region;

use crate::support::open_on_the_world;

/// The words are `AnotherHub`'s, in its unit test.
#[spec_link::spec(
    "updates/build-line.md",
    "a-hub-on-another-version-that-the-app-leaves-alone-is-named-beside-the-app-s-version"
)]
#[gpui_kit::test]
fn a_hub_the_app_leaves_alone_is_named_and_resting_on_the_versions_shows_a_card(cx: &mut TestAppContext) {
    let mut world = World::default();
    world.hub = Some(HubBuild { version: "0.9.0", number: fake_hub::BUILD_NUMBER - 1, on_demand: false });
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the build line to name the hub", |ui| ui.build_line().other_hub.as_deref() == Some("0.9.0"));
    assert!(!ui.visible(Region::BuildLineCard.id()), "the card shows only once the pointer rests");

    ui.hover("version");
    ui.wait_out_a_tooltip();

    assert!(ui.visible(Region::BuildLineCard.id()));
}

#[spec_link::spec("updates/build-line.md", "the-build-line-ends-with-two-buttons-a-question-mark-and-then-a-gear")]
#[gpui_kit::test]
fn the_question_mark_comes_before_the_gear_and_its_menu_has_check_for_updates_then_changelog(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_the_world(cx, World::default());
    assert!(ui.bounds("help").right() <= ui.bounds("open-settings").left());

    ui.click("help");

    let top_of = |ui: &mut crate::support::Ui<'_>, label: &str| ui.labelled(label)[0].bounds().top();
    assert!(top_of(&mut ui, "Check for Updates") < top_of(&mut ui, "Changelog"));
}

/// The words are `Problem::summary`'s, in its unit test.
#[spec_link::spec(
    "updates/build-line.md",
    "a-problem-updating-shows-in-place-of-the-version-until-a-later-check-works"
)]
#[gpui_kit::test]
fn a_problem_updating_shows_in_place_of_the_version_and_resting_on_it_shows_a_card(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_the_world(cx, World::default());
    let problem = Problem { kind: Kind::Unreachable, detail: "connection refused".to_string() };

    ui.cx.update(|cx| desktop::updates::show_problem(problem, cx));
    assert!(ui.has("update-problem") && !ui.has("version"), "in place of the version");
    assert!(!ui.visible(Region::BuildLineCard.id()), "the card shows only once the pointer rests");
    ui.hover("update-problem");
    ui.wait_out_a_tooltip();

    assert!(ui.visible(Region::BuildLineCard.id()));
}
