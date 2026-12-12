// The train beside the workspace name and the station it opens in the same card.
use board::prelude::*;
use client_ui::on_boards::{StationView, WorkspaceView};

pub fn stations() -> Board {
    board("The station behind a workspace name").status(Status::Ready).of([
        says("Choose the train beside a workspace name to open its station in place."),
        section("Workspace details").id("hover").of([
            says("The train appears only for a matching station. A numbered name such as sants-4 still matches Barcelona Sants."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Train beside the name").of([frame("train", client_ui::on_boards::workspace_popover(WorkspaceView::Station))]),
                part("Hover or focus on the train").of([frame("revealed", client_ui::on_boards::workspace_popover(WorkspaceView::Revealed))]),
                part("No matching station").of([frame("custom", client_ui::on_boards::workspace_popover(WorkspaceView::Custom))]),
            ]),
            part("Motion").width(1204).of([says(
                "The station name fades in beside the train over FADE. The copy buttons stay in place. With Reduce Motion the name appears at once.",
            )]),
        ]),
        section("Station details").id("open").of([
            says("Use Workspace details to go back. Wikipedia opens in your browser. Press Escape or click outside to close."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("The zoom starts").of([frame("approach", client_ui::on_boards::station_view(StationView::Approach))]),
                part("The pulse spreads from Sants").of([frame("arrival", client_ui::on_boards::station_view(StationView::Arrival))]),
                part("At rest or with Reduce Motion").of([frame("station", client_ui::on_boards::station_view(StationView::Station))]),
            ]),
            part("Motion").width(1204).of([says(
                "The map zooms in over SCROLL. Halfway through, a pulse spreads from the station across the country over SCROLL. Both ease out and play once. The name and story stay still.",
            )]),
        ]),
    ])
}
