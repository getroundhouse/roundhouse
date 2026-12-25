#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::PlatformTextSystem;
use scenes::{Scene, mobile};
use spec_screens::{PHONE, report};

use super::components::{self, SHEETS};

// Each phone runtime uses four file descriptors on macOS. Leave room for the other UI tests under the 256 limit.
const MAX_SCREEN_WORKERS: usize = 12;

fn names() -> impl Iterator<Item = &'static str> {
    let screens = mobile().map(|screen| screen.name);
    screens.chain(SHEETS.iter().map(|sheet| sheet.name))
}

enum Work {
    Screen(Scene),
    Sheet(&'static components::Sheet),
}

#[test]
fn every_phone_screen_looks_as_approved() {
    look::preload_highlighting();
    let all: Vec<Work> = mobile().map(Work::Screen).chain(SHEETS.iter().map(Work::Sheet)).collect();
    let next = AtomicUsize::new(0);
    let available = std::thread::available_parallelism().map_or(4, usize::from);
    let workers = available.min(MAX_SCREEN_WORKERS).min(all.len().max(1));
    let mut per_item: Vec<Vec<String>> = vec![Vec::new(); all.len()];
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let all = &all;
            let next = &next;
            handles.push(scope.spawn(move || {
                let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
                let mut found = Vec::new();
                loop {
                    let ix = next.fetch_add(1, Ordering::Relaxed);
                    let Some(work) = all.get(ix) else { break };
                    let (name, picture) = match *work {
                        Work::Screen(screen) => (screen.name, screen.draw(&text_system).picture),
                        Work::Sheet(sheet) => (sheet.name, components::take(sheet, &text_system)),
                    };
                    let item_problems = PHONE.look_at(name, &picture);
                    if !item_problems.is_empty() {
                        found.push((ix, item_problems));
                    }
                }
                found
            }));
        }
        for handle in handles {
            for (ix, item_problems) in handle.join().unwrap() {
                per_item[ix] = item_problems;
            }
        }
    });
    let mut problems: Vec<String> = per_item.into_iter().flatten().collect();
    let names: Vec<&str> = names().collect();
    problems.extend(PHONE.without_a_screen(&names).into_iter().map(|name| format!("phone/{name}.png has no screen")));
    report(&problems);
}

/// Each name is an image, so two screens with one would share it, and the second would only ever redraw the first.
#[test]
fn every_phone_screen_has_a_different_name() {
    let mut seen = std::collections::HashSet::new();
    let twice: Vec<String> = names()
        .filter(|name| !seen.insert(*name))
        .map(|name| format!("{name} is the name of more than one screen"))
        .collect();
    report(&twice);
}
