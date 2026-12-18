#![cfg(test)]

use protocol::model::Title;
use test_hub::TestHub;

use super::screens::Step::{OpenChat, Tap, Type, WaitFor};
use super::screens::{Hub, Screen};
use super::worlds::{self, FOCUS_ROW};

fn example() -> TestHub {
    let hub = worlds::hub();
    let project = hub.project("timetable");
    let id = hub.workspace(&project, "trains");
    hub.update_workspace(&id, |w| {
        w.title = Title::tidied("Remember the sidebar width when switching between projects");
    });
    hub
}

pub(super) const DRAWER: &[Screen] = &[
    Screen {
        name: "workspace-drawer",
        hub: Hub::Holds(example),
        steps: &[OpenChat(FOCUS_ROW), Tap("back"), WaitFor("return-to-chat")],
    },
    Screen {
        name: "workspace-recent",
        hub: Hub::Holds(example),
        steps: &[Tap("workspace-search"), WaitFor("quick-new")],
    },
    Screen {
        name: "workspace-search",
        hub: Hub::Holds(example),
        steps: &[Tap("workspace-search"), Type("side"), WaitFor("result-ws-4")],
    },
    Screen {
        name: "workspace-no-match",
        hub: Hub::Holds(example),
        steps: &[Tap("workspace-search"), Type("no such workspace")],
    },
];
