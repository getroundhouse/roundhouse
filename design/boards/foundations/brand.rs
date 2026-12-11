// The Brand foundation board: who Roundhouse is wherever someone meets it. The mark, the app icon and the mark with the
// name are drawn from `look`. What the product stands for, its name and its colour as a material are written here.

use board::prelude::*;

pub fn brand() -> Board {
    board("Brand").status(Status::Exploring).of([
        says("Who Roundhouse is wherever someone meets it: what it stands for, its name, its mark, its colour, its pictures and how it sounds."),
        section("What it stands for").id("stands-for").of([
            says("Running many agents should feel calm, native and under control."),
            stack().of([
                explained(
                    "Calm",
                    "Quiet until it needs you. A light while an agent works, a brighter name when one needs you, and nothing else moves.",
                ),
                explained(
                    "Native",
                    "Not a web view. Rust all the way down, drawn on the GPU, and still when it's idle, so a window with nothing happening draws nothing.",
                ),
                explained(
                    "Under control",
                    "Hand it over, and know where it stands. Agents work with full access, so they rarely wait on you, and where each one stands is always plain.",
                ),
            ]),
        ]),
        section("The name").id("name").of([stack().of([
            explained(
                "Roundhouse",
                "After the round building where a railway services its locomotives, each in its own stall around one turntable.",
            ),
            explained("Rail is the theme for naming", "The mark beside every workspace is a roundhouse seen from above."),
            explained(
                "Written as a name",
                "Roundhouse, capitalised, wherever it's the product. A program's name is lowercase, such as roundhouse and roundhoused.",
            ),
        ])]),
        section("The mark").id("mark").of([
            stack().of([
                explained(
                    "A roundhouse seen from above",
                    "A fan of dots around a turntable. Each row has four more dots than the one inside it, the same distance apart along every row, so the fan keeps one pattern at any size.",
                ),
                explained(
                    "The app icon is the mark caught working",
                    "The fan in copper on a warm dark tile, with the agent's light held still just right of the middle of the inner row. It says what the app is for: many jobs, one being worked on. The fan at rest, without the light, is a second style.",
                ),
                explained(
                    "Each size has its own drawing",
                    "A big fan scaled down blurs, so smaller drawings have fewer rows, down to two, and below 128 pixels the dots sit on whole pixels. Every size keeps the mark's rule, but 16 pixels, whose one-pixel dots can't sit on the middle line.",
                ),
                explained(
                    "The menu bar has the mark in one ink",
                    "At rest, 26 by 16 points, as a template the menu bar colours as it does its own icons, so it's as tall as the icons beside it. Its turntable is as strong as its dots, since one ink has no quieter shade.",
                ),
            ]),
            frame("marks", values::marks()),
        ]),
        section("The mark with the name").id("lockup").of([
            says("The mark at rest beside the name, sized by the mark, as the site has them."),
            explained(
                "The name is one capital's height from the fan",
                "Measured from the fan's widest dots, since its edge is a row of dots that curves away above them, so the space looks as wide as the letters are tall.",
            ),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Where the brand leads").id("lockup-full").of([
                    says("The mark in copper, as in the site's header."),
                    frame("full", look::on_boards::lockup(look::on_boards::Lockup::Full)),
                ]),
                part("Where it signs off")
                    .id("lockup-quiet")
                    .of([says("Quieter, as in the site's footer."), frame("quiet", look::on_boards::lockup(look::on_boards::Lockup::Quiet))]),
            ]),
        ]),
        section("Copper").id("copper").of([stack().of([
            explained("The brand's colour", "The app icon's fan and the mark beside the name are copper."),
            explained(
                "A material, not only a colour",
                "Where the brand is shown large, as on the site, copper has a sheen that crosses it as the fan's light crosses the fan, and the main button is brushed copper. The app draws it flat.",
            ),
        ])]),
        section("Pictures").id("pictures").of([stack().of([explained(
            "Only the app's own screens",
            "A picture of the app is one of its real screens, as the gallery draws it, never a mock-up.",
        )])]),
        section("Voice")
            .id("voice")
            .of([says("Not settled yet. How Roundhouse sounds is starting to show in the guide's newest pages, and #3663 settles it.")]),
    ])
}
