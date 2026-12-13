// The whole trip in one glance from the station card.
use board::prelude::*;
use client_ui::on_boards::Atlas;

pub fn project_stations() -> Board {
    board("Stations on the map").of([
        says("See how far you’ve traveled. Count workspaces with station names in creation order, including archived ones. Each leg adds the shortest distance over the globe between its two stations."),
        section("Opening a larger map").of([
            says("Project stations opens the full map. A station gets one pin even when several workspaces share it. The station you came from pulses gently. Reduce Motion holds it still. Station details or Escape returns to the card."),
            frame("way-in", client_ui::on_boards::atlas_entry()),
        ]),
        question("Q1", "Where should the distance appear?").of([
            says("The map appears all at once. Eight workspaces share seven stations. The return to Barcelona adds 10,462 km to the total."),
            option("globe", "Two hemispheres").of([
                frame("pair", client_ui::on_boards::atlas(Atlas::Hemispheres)),
                cost("Both sides of the world fit at once. The pins alone leave you to guess how the distance adds up."),
            ]),
            option("map", "One connected map").of([
                frame("threads", client_ui::on_boards::atlas(Atlas::Connections)),
                cost("A fine line connects successive workspaces. In a long project the crossings can hide the geography."),
            ]),
            option("small", "Inside the card").of([
                frame("pocket", client_ui::on_boards::atlas(Atlas::Card)),
                cost("A small map and the total fit under the story. The card gets taller and the map has no room for labels."),
            ]),
            recommend("map", "Each line shows a distance that went into the total. You can take in the whole trip at a glance."),
        ]),
        question("Q2", "Which workspaces make up the trip?").of([
            says("Two projects have 250 and 50 workspaces. The larger one has used every station name. Highlight arrivals at the station you opened and keep the other routes faint."),
            option("personal", "All projects").of([
                frame("across", client_ui::on_boards::atlas(Atlas::AcrossProjects)),
                cost("Every new workspace with a station name adds to one journey. Some connections cross projects."),
            ]),
            option("per-project", "This project").of([
                frame("within", client_ui::on_boards::atlas(Atlas::Project)),
                cost("Each project starts fresh and grows separately. The maps look much alike once they have the same stations."),
            ]),
            recommend("personal", "You can open any station card and see the same running total, even on the first workspace in a project."),
        ]),
        section("Hundreds of workspaces").of([
            says("The same maps with every station in the catalog. Drawing every connection equally makes the individual trips hard to see."),
            frame("crowded", client_ui::on_boards::atlas(Atlas::Many)),
            frame("routes", client_ui::on_boards::atlas(Atlas::ManyConnections)),
            frame("all-routes", client_ui::on_boards::atlas(Atlas::AllRoutes)),
        ]),
    ])
}
