// A second step from the station card into the project's history.
use board::prelude::*;
use client_ui::on_boards::Atlas;

pub fn project_stations() -> Board {
    board("The stations in a project").of([
        says("Start at the station behind a workspace name and follow the project's workspaces in the order they were created."),
        section("From the card").of([
            says("Project stations opens the whole view at this workspace. Station details or Escape returns to this card."),
            frame("entry", client_ui::on_boards::atlas_entry()),
        ]),
        question("Q1", "How should the project show its stations?").of([
            says("Each line follows eight workspaces. The fourth and eighth share a station. Choose a visit or step through with the arrow keys."),
            option("globe", "Globe and visits").of([
                frame("orbit", client_ui::on_boards::atlas(Atlas::Globe)),
                cost("The globe hides distant stations. The list keeps them within reach."),
            ]),
            option("map", "World map").of([
                frame("world", client_ui::on_boards::atlas(Atlas::Map)),
                cost("Every pin stays in view, but a busy city needs room for several visits."),
            ]),
            option("local", "Station by station").of([
                frame("region", client_ui::on_boards::atlas(Atlas::Local)),
                cost("The line gives every workspace a stop. The map trades the whole route for a closer look at one place."),
            ]),
            option("replay", "Journey in motion").of([
                frame("horizon", client_ui::on_boards::atlas(Atlas::Replay)),
                cost("The journey is easiest to follow in motion. A long project needs a scrolling line."),
            ]),
            recommend(
                "globe",
                "The globe shows how far apart the stops are. The list keeps every visit in order, including the return to Barcelona.",
            ),
        ]),
    ])
}
