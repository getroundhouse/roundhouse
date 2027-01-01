#![cfg(test)]
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use desktop_scenes::{Scene, screens};
use gpui_kit::PlatformTextSystem;
use spec_screens::{DESKTOP, report};

use super::{
    banner_kinds, bar_kinds, baselines, button_states, cards, dialog_widths, elsewhere_strip, empty_kinds,
    field_states, key_kinds, lines, list_rows, mark_states, menu_rows, pull_requests, small_things, switch_kinds,
    tab_widths, toggle_states, tooltips,
};

// On a 16-core Mac, 12 workers checked the screens as fast as 16 with a quarter less CPU time.
const MAX_SCREEN_WORKERS: usize = 12;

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
    let all: Vec<Scene> = screens().collect();
    let next = AtomicUsize::new(0);
    let available = std::thread::available_parallelism().map_or(4, usize::from);
    let workers = available.min(MAX_SCREEN_WORKERS).min(all.len().max(1));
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
                    let name = screen.name();
                    let _checking = CheckingScreen(name);
                    let desktop_scenes::Capture { picture, problems: capture_problems, .. } = screen.draw(&text_system);
                    let screen_problems = if capture_problems.is_empty() {
                        DESKTOP.look_at(name, &picture)
                    } else {
                        DESKTOP.keep_to_look_at(name, &picture);
                        capture_problems.into_iter().map(|problem| format!("{name}: {problem}")).collect()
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
        .map(Scene::name)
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
        .chain(super::model_selection::NAMES)
        .chain(super::model_settings::CASES.map(|(name, ..)| name))
        .chain(super::diagnostics::CASES.map(|(name, ..)| name))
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
        .map(Scene::name)
        .filter(|name| !seen.insert(*name))
        .map(|name| format!("{name} is the name of more than one screen"))
        .collect();
    report(&twice);
}
