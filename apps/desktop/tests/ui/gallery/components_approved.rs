#![cfg(test)]
use std::sync::Arc;

use gpui_kit::PlatformTextSystem;
use spec_screens::{DESKTOP, report};

use super::{
    banner_kinds, bar_kinds, button_states, cards, dialog_widths, empty_kinds, field_states, key_kinds, lines,
    list_rows, menu_rows, small_things, switch_kinds, tab_widths, toggle_states, tooltips,
};

#[test]
fn every_kind_of_button_in_every_state_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = button_states::draw(&text_system);

    let mut problems = DESKTOP.look_at(button_states::NAME, &picture);
    problems.extend(places.look_at(button_states::NAME));
    report(&problems);
}

#[test]
fn every_kind_of_field_in_every_state_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = field_states::draw(&text_system);

    let mut problems = DESKTOP.look_at(field_states::NAME, &picture);
    problems.extend(places.look_at(field_states::NAME));
    report(&problems);
}

#[test]
fn every_state_of_a_toggle_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let picture = toggle_states::draw(&text_system);

    report(&DESKTOP.look_at(toggle_states::NAME, &picture));
}

#[test]
fn every_kind_of_menu_row_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = menu_rows::draw(&text_system);

    let mut problems = DESKTOP.look_at(menu_rows::NAME, &picture);
    problems.extend(places.look_at(menu_rows::NAME));
    report(&problems);
}

#[test]
fn every_kind_of_switch_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = switch_kinds::draw(&text_system);

    let mut problems = DESKTOP.look_at(switch_kinds::NAME, &picture);
    problems.extend(places.look_at(switch_kinds::NAME));
    report(&problems);
}

#[test]
fn every_width_of_dialog_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = dialog_widths::draw(&text_system);

    let mut problems = DESKTOP.look_at(dialog_widths::NAME, &picture);
    problems.extend(places.look_at(dialog_widths::NAME));
    report(&problems);
}

#[test]
fn every_kind_and_width_of_card_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = cards::draw(&text_system);

    let mut problems = DESKTOP.look_at(cards::NAME, &picture);
    problems.extend(places.look_at(cards::NAME));
    report(&problems);
}

#[test]
fn every_kind_of_bar_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = bar_kinds::draw(&text_system);

    let mut problems = DESKTOP.look_at(bar_kinds::NAME, &picture);
    problems.extend(places.look_at(bar_kinds::NAME));
    report(&problems);
}

#[test]
fn every_width_of_tab_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = tab_widths::draw(&text_system);

    let mut problems = DESKTOP.look_at(tab_widths::NAME, &picture);
    problems.extend(places.look_at(tab_widths::NAME));
    report(&problems);
}

#[test]
fn every_size_of_list_row_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let picture = list_rows::draw(&text_system);

    report(&DESKTOP.look_at(list_rows::NAME, &picture));
}

#[test]
fn every_kind_of_banner_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = banner_kinds::draw(&text_system);

    let mut problems = DESKTOP.look_at(banner_kinds::NAME, &picture);
    problems.extend(places.look_at(banner_kinds::NAME));
    report(&problems);
}

#[test]
fn every_kind_of_empty_pane_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = empty_kinds::draw(&text_system);

    let mut problems = DESKTOP.look_at(empty_kinds::NAME, &picture);
    problems.extend(places.look_at(empty_kinds::NAME));
    report(&problems);
}

#[test]
fn every_way_a_line_is_drawn_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let picture = lines::draw(&text_system);

    report(&DESKTOP.look_at(lines::NAME, &picture));
}

#[test]
fn every_tooltip_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let picture = tooltips::draw(&text_system);

    report(&DESKTOP.look_at(tooltips::NAME, &picture));
}

#[test]
fn every_kind_of_key_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let (picture, places) = key_kinds::draw(&text_system);

    let mut problems = DESKTOP.look_at(key_kinds::NAME, &picture);
    problems.extend(places.look_at(key_kinds::NAME));
    report(&problems);
}

#[test]
fn every_pill_chip_badge_and_count_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut problems = Vec::new();

    for (name, (picture, places)) in [
        (small_things::PILLS, small_things::pills(&text_system)),
        (small_things::CHIPS, small_things::chips(&text_system)),
        (small_things::BADGES, small_things::badges(&text_system)),
        (small_things::COUNTS, small_things::counts(&text_system)),
    ] {
        problems.extend(DESKTOP.look_at(name, &picture));
        problems.extend(places.look_at(name));
    }
    report(&problems);
}
