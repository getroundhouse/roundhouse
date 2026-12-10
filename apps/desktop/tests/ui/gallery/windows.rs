//! A screen's whole window, before the gallery crops it to the screen's frame, which a design board shows as
//! `screen("…").window()`, so a part is judged in its place. It's drawn only when asked for, by the screen's name, as
//! `docs/reference/boards.md` says, since every screen's window is more than anyone looks at. Each goes in
//! `.context/gallery/windows/`. With `ROUNDHOUSE_BUILT` set, for a checkout with a change a board shows as an option,
//! each goes in `.context/gallery/built/<its value>/windows/`, with the screen as the gallery crops it beside that
//! folder.

#![cfg(test)]

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::PlatformTextSystem;

use super::capture::take_with_its_window;
use super::screens_approved::screens;

/// The screens to draw, by name, with a comma between.
const WINDOWS: &str = "ROUNDHOUSE_WINDOWS";
/// What a board calls the build they're drawn from, such as `red`.
const BUILT: &str = "ROUNDHOUSE_BUILT";

#[test]
#[ignore = "draws the windows it's asked for, to look at"]
fn the_screens_asked_for_are_drawn_in_their_windows() {
    let asked = std::env::var(WINDOWS).unwrap_or_else(|_| panic!("set {WINDOWS} to the screens to draw, by name"));
    let asked: Vec<&str> = asked.split(',').map(str::trim).filter(|name| !name.is_empty()).collect();
    let unknown: Vec<&&str> = asked.iter().filter(|name| !screens().any(|screen| screen.name == **name)).collect();
    assert!(unknown.is_empty(), "the gallery has no screen named {unknown:?}");
    let drawn = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.context/gallery");
    let built = std::env::var(BUILT).ok().map(|built| {
        let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        assert!(!built.is_empty() && built.chars().all(fits), "{BUILT} is letters, digits, `-`, `_` and `.`");
        drawn.join("built").join(built)
    });
    let windows = built.as_ref().unwrap_or(&drawn).join("windows");
    std::fs::create_dir_all(&windows).unwrap();
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut problems = Vec::new();
    for screen in screens().filter(|screen| asked.contains(&screen.name)) {
        let (picture, window, capture_problems) = take_with_its_window(screen, &text_system);
        problems.extend(capture_problems.into_iter().map(|problem| format!("{}: {problem}", screen.name)));
        window.save(windows.join(format!("{}.png", screen.name))).unwrap();
        // A build's own picture of the screen, since the one in `.context/gallery` is the checkout's without the
        // change.
        if let Some(built) = &built {
            picture.image.save(built.join(format!("{}.png", screen.name))).unwrap();
        }
    }
    eprintln!("wrote {} windows to {}", asked.len(), windows.canonicalize().unwrap().display());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
