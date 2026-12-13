// The train at the end of the Name row and the station it opens in the same card.
use board::prelude::*;
use client_ui::on_boards::{StationView, WorkspaceView};

pub fn stations() -> Board {
    board("The station behind a workspace name").status(Status::Ready).of([
        says("Choose the train at the right of the Name row to open its station in place."),
        section("Workspace details").id("hover").of([
            says("The train appears only for a matching station. A numbered name such as sants-4 still matches Barcelona Sants."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Train at the far right").of([frame("train", client_ui::on_boards::workspace_popover(WorkspaceView::Station))]),
                part("Hover over the train").of([screen("workspace-card-station-name").id("revealed").cut(16, 35, 380, 146)]),
                part("No matching station").of([frame("custom", client_ui::on_boards::workspace_popover(WorkspaceView::Custom))]),
            ]),
            part("Motion").width(1204).of([says(
                "Hover or focus on the train to reveal the station name to its left. Copy stays beside the workspace name. The station name fades in over FADE. With Reduce Motion it appears at once.",
            )]),
        ]),
        section("Station details").id("open").of([
            says("Use Workspace details to go back. Press Escape or click outside to close."),
            says("Long station names wrap with 1.2 line spacing. Wikipedia lines up with the first line, clear of the pointer that clicked the train. It opens the article in your browser."),
            says("Below the name, the country and “Train station” share a line, separated by a middle dot. The flag comes first when the system can draw it."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("The zoom starts").of([frame("approach", client_ui::on_boards::station_view(StationView::Approach))]),
                part("The pulse spreads from Sants").of([frame("arrival", client_ui::on_boards::station_view(StationView::Arrival))]),
                part("After the zoom or with Reduce Motion").of([frame("station", client_ui::on_boards::station_view(StationView::Station))]),
            ]),
            part("Motion").width(1204).of([says(
                "The map zooms in over SCROLL. Halfway through, the crosshairs and coordinates fade in as the pulse spreads across the country over SCROLL. Both ease out and play once. The rings then expand and soften every 2.4 seconds while the station card is open. The outer ring follows the inner one by 150 ms. The pin stays still. Going back or closing the card stops the pulse. Reduce Motion shows the finished map at once.",
            )]),
        ]),
        section("Coordinates").id("coordinates").of([
            says("The crosshairs meet at the center of the pin. Latitude sits in the horizontal line on the left and longitude in the vertical line at the bottom. The city name stays to the right."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Lines over land").width(380).of([screen("workspace-card-ogilvie").cut(16, 35, 380, 425)]),
                part("South and west").width(380).of([screen("workspace-card-retiro").cut(16, 35, 380, 396)]),
                part("Three digits of longitude").width(380).of([screen("workspace-card-embarcadero").cut(16, 35, 380, 396)]),
            ]),
        ]),
    ])
}
