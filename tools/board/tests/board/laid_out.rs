// A board laid out by its author: a column of sections beside the rail and a question, a note beside what it's
// pinned to, and a row reused with a helper. It's held to the source check, as a board in `design/boards` is.

use board::prelude::*;

fn ws_row(id: &'static str, name: &str, chosen: bool) -> Part {
    holder("row", look::list_row(id, RowSize::Regular).chosen(chosen))
        .of([across().gap(Space::Small).of([mark(Signal::Working).work(Work::Open), text(name)])])
}

fn nav_row(id: &'static str, glyph: Lucide, name: &str, chosen: bool) -> Part {
    holder(id, look::list_row(id, RowSize::Regular).chosen(chosen))
        .of([across().gap(Space::Small).ink(Color::text_muted()).of([icon(glyph).size(IconSize::Large), words(name)])])
}

pub(crate) fn laid_out() -> Board {
    board("Search in the sidebar").of([
        says("Where search lives in the sidebar, and what it finds."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            stack().gap(Space::XXLarge).width(560).of([
                section("Now").id("now").of([
                    says("The sidebar as built. Search's row does nothing when pressed."),
                    across().gap(Space::Large).align(Align::Start).of([
                        stack().width(Length::Sidebar).fill(Color::sidebar()).pad(Space::XSmall).gap(Space::XSmall).of(
                            [
                                nav_row("home", Lucide::House, "Home", true),
                                nav_row("search", Lucide::Search, "Search", false),
                                shape(Shape::Rule, Color::edge()),
                                reuse("euston", ws_row("euston", "Show PR state in the sidebar", false)),
                                reuse("york", ws_row("york", "Retry a failed setup", false)),
                            ],
                        ),
                        note("search", "Pressing it does nothing yet.").width(200),
                    ]),
                ]),
                section("A match").of([
                    says("What search found, highlighted in the row's name."),
                    across().typeset(Type::Body).of([
                        text("Retry a failed ").ink(Color::text_muted()),
                        panel()
                            .fill(Color::current())
                            .strength(Strength::Medium)
                            .corner(Corner::InlineControl)
                            .of([text("set").ink(Color::text())]),
                        text("up").ink(Color::text_muted()),
                    ]),
                ]),
            ]),
            stack().gap(Space::XXLarge).of([
                rail(),
                question("Q1", "Where does search live?").options(Arrange::Across).of([
                    says("Search finds workspaces by name, as decided. This is where you type it."),
                    option("field", "A field at the top").of([
                        stack().width(Length::Sidebar).fill(Color::sidebar()).pad(Space::XSmall).gap(Space::XSmall).of(
                            [
                                across()
                                    .id("search-field")
                                    .height(28)
                                    .gap(Space::Small)
                                    .pad_x(Space::Small)
                                    .fill(Color::inset())
                                    .edge(Color::control_edge())
                                    .corner(Corner::Control)
                                    .of([icon(Lucide::Search).ink(Color::text_muted()), text("set")]),
                                text("2 of 14").typeset(Type::Detail).ink(Color::text_faint()),
                            ],
                        ),
                        cost(
                            "Takes Search's row, so the sidebar is no taller. Can only filter what the sidebar lists.",
                        ),
                    ]),
                    option("palette", "A command palette").of([
                        stack()
                            .width(Length::Dialog(DialogWidth::Small))
                            .fill(Color::raised())
                            .edge(Color::edge())
                            .corner(Corner::Card)
                            .pad(Space::Small)
                            .gap(Space::XSmall)
                            .of([
                                across().gap(Space::Small).pad(Space::Small).of([
                                    icon(Lucide::Search).ink(Color::text_muted()),
                                    text("set").flex(Flex::Grow),
                                    frame("palette-key", look::key(KeyKind::Capped, "cmd-k")),
                                ]),
                                shape(Shape::Rule, Color::edge()),
                                reuse("palette-row", ws_row("palette-row", "Retry a failed setup", true)),
                            ]),
                        cost("A new surface, about the size of a small dialog, and a key to learn."),
                    ]),
                    recommend(
                        "palette",
                        "What search covers past names isn't settled, and the palette can take it on.",
                    ),
                ]),
            ]),
        ]),
        decided("2026-11-28, from the chat", "Workspaces by name, in every project of the hub.")
            .name("What search finds"),
    ])
}
