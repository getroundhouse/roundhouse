#![cfg(test)]

use super::folder::record_into_its_folder;
use crate::gallery::steps::{Clip, Frames, Shot, Step, Target};
use crate::gallery::workspace_screens::at_sants;

#[test]
#[ignore = "records a clip, to watch"]
fn station_from_the_workspace_title() {
    record_into_its_folder(&Clip {
        name: "station-from-the-workspace-title",
        hub: at_sants,
        steps: &[Step::Select("sants-4")],
        shots: &[
            Shot::Hold(Frames(20)),
            Shot::Point(Target::Id("workspace-title")),
            Shot::Hold(Frames(85)),
            Shot::Point(Target::Id("station")),
            Shot::Hold(Frames(58)),
            Shot::Click(Target::Id("station")),
            Shot::Hold(Frames(495)),
            Shot::Click(Target::Id("station-back")),
            Shot::Hold(Frames(36)),
        ],
    });
}
