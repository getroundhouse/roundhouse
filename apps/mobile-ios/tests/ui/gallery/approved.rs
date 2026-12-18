#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::PlatformTextSystem;
use spec_screens::{PHONE, report};

use super::capture;
use super::changes::CHANGES;
use super::components::{self, SHEETS};
use super::question_screens::QUESTIONS;
use super::screens::{Device, ON_AN_IPAD, SCREENS, Screen};
use super::voice_screens::VOICE;

fn phone_screens() -> impl Iterator<Item = &'static Screen> {
    SCREENS.iter().chain(QUESTIONS).chain(CHANGES).chain(VOICE).chain(super::drawer::DRAWER)
}

fn names() -> impl Iterator<Item = &'static str> {
    let screens = phone_screens().chain(ON_AN_IPAD).map(|screen| screen.name);
    screens.chain(SHEETS.iter().map(|sheet| sheet.name))
}

enum Work {
    Screen(&'static Screen, Device),
    Sheet(&'static components::Sheet),
}

#[test]
fn every_phone_screen_looks_as_approved() {
    look::preload_highlighting();
    let all: Vec<Work> = phone_screens()
        .map(|screen| Work::Screen(screen, Device::Phone))
        .chain(ON_AN_IPAD.iter().map(|screen| Work::Screen(screen, Device::IpadOnItsSide)))
        .chain(SHEETS.iter().map(Work::Sheet))
        .collect();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get).min(all.len().max(1));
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
                        Work::Screen(screen, device) => (screen.name, capture::take(screen, device, &text_system)),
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
