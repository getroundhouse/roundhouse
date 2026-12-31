use protocol::model::Title;
use test_hub::{TestHub, Turn};

use super::super::approval_chats;
use super::super::frame::{CHAT, COMPOSER, SIDEBAR};
use super::common::{OPEN, SELECT, STUDIO, page};
use super::{
    Screen, Step, accounts, comparisons, edits, file_bar, lists, machines, notices, projects, providers, ranges,
    updates, worlds, writing,
};

pub(crate) fn screens() -> impl Iterator<Item = &'static Screen> {
    EXAMPLES
        .iter()
        .chain(comparisons::EXAMPLES)
        .chain(edits::EXAMPLES)
        .chain(file_bar::EXAMPLES)
        .chain(machines::EXAMPLES)
        .chain(providers::EXAMPLES)
        .chain(accounts::EXAMPLES)
        .chain(projects::EXAMPLES)
        .chain(lists::EXAMPLES)
        .chain(notices::EXAMPLES)
        .chain(ranges::EXAMPLES)
        .chain(writing::EXAMPLES)
        .chain(updates::EXAMPLES)
}

const EXAMPLES: &[Screen] = &[
    page(
        "access-on-studio",
        worlds::conversation,
        &[SELECT, STUDIO, OPEN, Step::Click("settings-page-computer-access")],
    ),
    page("access-local", worlds::conversation, &[SELECT, OPEN, Step::Click("settings-page-computer-access")]),
    Screen { name: "chat-on-studio", hub: Some(connected_computers), frame: CHAT, steps: &[SELECT, STUDIO] },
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

fn connected_computers() -> TestHub {
    let messages = spec_screens::chats::answered(
        "Which computers can you use?",
        "The workspace runs on **Mac Studio**. I can ask to run commands on two other Macs.\n\n\
         - **MacBook Pro**, where you sent this message\n\
         - **Mac mini**\n\n\
         You can approve requests for either Mac in this chat.",
    );
    let hub = TestHub::new();
    let focus = worlds::sidebar(&hub);
    hub.update_workspace(&focus, |workspace| {
        workspace.title = Title::tidied("Show PR state in the sidebar");
        workspace.branch = "sidebar-pr-state".into();
    });
    hub.chat(&focus, Turn::Idle, messages);
    hub
}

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
