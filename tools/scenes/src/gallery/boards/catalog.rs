use super::super::approval_chats;
use super::super::frame::{COMPOSER, SIDEBAR};
use super::common::{SELECT, STUDIO};
use super::{
    Screen, Step, accounts, edits, file_bar, lists, machines, projects, providers, ranges, updates, worlds, writing,
};

pub(crate) fn screens() -> impl Iterator<Item = &'static Screen> {
    EXAMPLES
        .iter()
        .chain(edits::EXAMPLES)
        .chain(file_bar::EXAMPLES)
        .chain(machines::EXAMPLES)
        .chain(providers::EXAMPLES)
        .chain(accounts::EXAMPLES)
        .chain(projects::EXAMPLES)
        .chain(lists::EXAMPLES)
        .chain(ranges::EXAMPLES)
        .chain(writing::EXAMPLES)
        .chain(updates::EXAMPLES)
}

const EXAMPLES: &[Screen] = &[
    Screen {
        name: "sidebar-on-studio",
        hub: Some(worlds::conversation),
        frame: SIDEBAR,
        steps: &[SELECT, STUDIO, Step::Click("home"), Step::MoveAway],
    },
    Screen {
        name: "approval-draft",
        hub: Some(worlds::planning),
        frame: COMPOSER,
        steps: &[SELECT, Step::Type("Also check what happens when the hub is offline.")],
    },
    Screen {
        name: "approval-link",
        hub: Some(worlds::planning),
        frame: COMPOSER,
        steps: &[SELECT, Step::Type("Please send me the link when it’s filed.")],
    },
    Screen { name: "before-patch", hub: Some(approval_chats::before_patch), frame: COMPOSER, steps: &[SELECT] },
];

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::PlatformTextSystem;

    #[test]
    fn the_script_preview_keeps_the_same_hub_and_provider_ids_across_renders() {
        let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
        let view = crate::find("script-variables-narrow").unwrap();
        let first = view.draw(&text).picture.image;
        let next = view.draw(&text).picture.image;
        assert!(first == next, "the script preview changed when drawn on a fresh hub");
    }

    #[test]
    fn every_additional_scene_draws_from_its_fixture() {
        let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
        let pages = crate::settings::PAGES.iter().map(|&(name, _)| name);
        for name in super::screens().map(|view| view.name).chain(pages) {
            let capture = crate::find(name).unwrap().draw(&text);
            assert!(capture.problems.is_empty(), "{}: {:?}", name, capture.problems);
            assert!(capture.picture.settled, "{name}");
        }
    }
}
