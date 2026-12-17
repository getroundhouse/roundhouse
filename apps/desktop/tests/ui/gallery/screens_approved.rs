#![cfg(test)]
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use diff_screens::DIFF_SCREENS;
use gpui_kit::PlatformTextSystem;
use spec_screens::{DESKTOP, report};
use tool_screens::TOOL_SCREENS;
use update_screens::UPDATE_SCREENS;

use super::screens::SCREENS;
use super::{
    approval_chats, background_chats, banner_kinds, bar_kinds, baselines, button_states, cache_screens, call_screens,
    capture, cards, compaction_chats, component_screens, context_screens, conversation_chats, dialog_widths,
    dictation_screens, diff_screens, elsewhere_strip, empty_kinds, failure_chats, failures_in_a_row, field_states,
    home_screens, key_kinds, lines, list_rows, mark_states, menu_rows, own_turn_chats, proposal_chats, pull_requests,
    settings_screens, sidebar_screens, small_things, steps, subagent_chats, switch_kinds, tab_widths, terminal_screens,
    toggle_states, tool_screens, tooltips, turn_screens, update_screens, workspace_screens,
};

#[test]
fn every_state_of_a_pull_request_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let missing = pull_requests::missing().into_iter().map(|kind| format!("no state of the kind {kind} is drawn"));
    let mut problems: Vec<String> = missing.collect();

    let picture = pull_requests::draw(&text_system);

    problems.extend(DESKTOP.look_at(pull_requests::NAME, &picture));
    report(&problems);
}

#[test]
fn the_strip_over_another_app_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let picture = elsewhere_strip::draw(&text_system);
    report(&DESKTOP.look_at(elsewhere_strip::NAME, &picture));
}

#[test]
fn every_state_of_the_mark_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

    let picture = mark_states::draw(&text_system);
    let at_one_pixel = mark_states::draw_at_one_pixel(&text_system);

    let mut problems = DESKTOP.look_at(mark_states::NAME, &picture);
    problems.extend(DESKTOP.look_at(mark_states::AT_ONE_PIXEL, &at_one_pixel));
    report(&problems);
}

#[test]
fn text_of_every_kind_sits_on_body_texts_baseline_at_every_scale() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut problems = Vec::new();

    for scale in baselines::SCALES {
        for (row, [body, small, code]) in baselines::bottoms(&text_system, scale).into_iter().enumerate() {
            if (small, code) != (body, body) {
                problems.push(format!("at {scale}x, row {row}: body ends on {body}, small on {small}, code on {code}"));
            }
        }
    }

    assert!(problems.is_empty(), "text off body text's baseline:\n{}", problems.join("\n"));
}

fn check_all_screens() -> Vec<String> {
    look::preload_highlighting();
    let all: Vec<&'static steps::Screen> = screens().collect();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get).min(all.len().max(1));
    let mut per_screen: Vec<Vec<String>> = vec![Vec::new(); all.len()];
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let all = &all;
            let next = &next;
            handles.push(scope.spawn(move || {
                // One per worker avoids CoreText's RwLock contention while keeping each worker's font cache warm.
                let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
                let mut found = Vec::new();
                loop {
                    let ix = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&screen) = all.get(ix) else { break };
                    let _checking = CheckingScreen(screen.name);
                    let (picture, capture_problems) = capture::take(screen, &text_system);
                    let screen_problems = if capture_problems.is_empty() {
                        DESKTOP.look_at(screen.name, &picture)
                    } else {
                        DESKTOP.keep_to_look_at(screen.name, &picture);
                        capture_problems.into_iter().map(|problem| format!("{}: {problem}", screen.name)).collect()
                    };
                    if !screen_problems.is_empty() {
                        found.push((ix, screen_problems));
                    }
                }
                found
            }));
        }
        for handle in handles {
            for (ix, screen_problems) in handle.join().unwrap() {
                per_screen[ix] = screen_problems;
            }
        }
    });
    per_screen.into_iter().flatten().collect()
}

#[test]
fn every_screen_looks_as_approved() {
    let mut problems = check_all_screens();
    let names: Vec<&str> = screens()
        .map(|s| s.name)
        .chain([
            pull_requests::NAME,
            elsewhere_strip::NAME,
            mark_states::NAME,
            mark_states::AT_ONE_PIXEL,
            button_states::NAME,
            key_kinds::NAME,
            toggle_states::NAME,
            tooltips::NAME,
            small_things::PILLS,
            small_things::BADGES,
            small_things::COUNTS,
            switch_kinds::NAME,
            tab_widths::NAME,
            bar_kinds::NAME,
            dialog_widths::NAME,
            cards::NAME,
            menu_rows::NAME,
            list_rows::NAME,
            lines::NAME,
            empty_kinds::NAME,
            banner_kinds::NAME,
            field_states::NAME,
        ])
        .chain(super::agent_picker::NAMES)
        .collect();
    problems.extend(DESKTOP.without_a_screen(&names).into_iter().map(|name| format!("{name}.png has no screen")));
    report(&problems);
}

struct CheckingScreen(&'static str);

impl Drop for CheckingScreen {
    fn drop(&mut self) {
        // Keep the original panic and its location in the test output.
        if std::thread::panicking() {
            eprintln!("While checking gallery screen {:?}", self.0);
        }
    }
}

/// Each name is an image, so two screens with one would share it, and the second would only ever redraw the first.
#[test]
fn every_screen_has_a_different_name() {
    let mut seen = std::collections::HashSet::new();
    let twice: Vec<String> = screens()
        .map(|screen| screen.name)
        .filter(|name| !seen.insert(*name))
        .map(|name| format!("{name} is the name of more than one screen"))
        .collect();
    report(&twice);
}

/// Every screen the gallery captures from the app. A sheet a gallery draws by itself isn't one.
pub(super) fn screens() -> impl Iterator<Item = &'static steps::Screen> {
    SCREENS
        .iter()
        .chain(super::codex_screens::SCREENS)
        .chain(context_screens::SCREENS)
        .chain(approval_chats::SCREENS)
        .chain(DIFF_SCREENS)
        .chain(TOOL_SCREENS)
        .chain(subagent_chats::SCREENS)
        .chain(proposal_chats::SCREENS)
        .chain(background_chats::SCREENS)
        .chain(own_turn_chats::SCREENS)
        .chain(compaction_chats::SCREENS)
        .chain(conversation_chats::SCREENS)
        .chain(failure_chats::SCREENS)
        .chain(failures_in_a_row::SCREENS)
        .chain(super::reference_screens::SCREENS)
        .chain(super::restart_screens::SCREENS)
        .chain(cache_screens::SCREENS)
        .chain(terminal_screens::SCREENS)
        .chain(UPDATE_SCREENS)
        .chain(workspace_screens::SCREENS)
        .chain(super::unseen_screens::SCREENS)
        .chain(turn_screens::SCREENS)
        .chain(call_screens::SCREENS)
        .chain(sidebar_screens::SCREENS)
        .chain(super::add_project_screens::SCREENS)
        .chain(super::archive_screens::SCREENS)
        .chain(home_screens::SCREENS)
        .chain(super::palette_screens::SCREENS)
        .chain(settings_screens::SCREENS)
        .chain(super::git_screens::SCREENS)
        .chain(super::git_app_screens::SCREENS)
        .chain(super::provider_screens::SCREENS)
        .chain(super::tool_server_screens::SCREENS)
        .chain(super::oauth_screens::SCREENS)
        .chain(dictation_screens::SCREENS)
        .chain(super::microphone_screens::SCREENS)
        .chain(component_screens::SCREENS)
        .chain(super::prompt_screens::SCREENS)
        .chain(super::goal_screens::SCREENS)
        .chain(super::steps_screens::SCREENS)
        .chain(super::tall_image::SCREENS)
}
