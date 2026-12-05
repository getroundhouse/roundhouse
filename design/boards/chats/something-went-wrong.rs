// Something went wrong: one rule for how the app says a failure, from the eight places the gallery shows one.
//
// How each use is now is the gallery's picture, cut to the failure in its place. A banner, a card, a badge, a pill, a
// chip and a button are `look`'s. A failure line, the working line and dictation's status box aren't built in `look`,
// so they're drafts in tokens, each written from the code that draws it: `transcript/src/rows/line.rs`,
// `transcript/src/rows/tail/ending.rs` and `client-ui/src/status_box.rs`.

use board::prelude::*;

// A faint line over a drawing, saying what it is.
fn label(words: &str) -> Part {
    text(words).typeset(Type::Detail).ink(Color::text_faint())
}

fn body(words: &str, width: u16) -> Part {
    text(words).typeset(Type::Body).ink(Color::text_muted()).width(width)
}

fn strong(words: &str, width: u16) -> Part {
    text(words).typeset(Type::Body).emphasis(true).ink(Color::text()).width(width)
}

fn th(words: &str, width: u16) -> Part {
    text(words).typeset(Type::Detail).ink(Color::text_faint()).width(width)
}

// One of the eight as it is now: its name, a note naming its form, and the gallery's picture of it in its place.
fn now_use(id: &str, name: &str, picture: Part, form: Part) -> Part {
    stack().id(id).gap(Space::Small).of([text(name).typeset(Type::Body).emphasis(true).ink(Color::text()), form, picture])
}

// A line of the rule: what's asked.
fn asked(question: &str) -> Part {
    strong(question, 430)
}

// The chat's column as the gallery draws it: 880pt, with 16pt at each side, so what's in it is 848pt wide.
fn chat_column() -> Part {
    stack().width(880).fill(Color::pane()).pad_x(Space::Large).pad_y(Space::Medium)
}

fn agent_says(words: &str) -> Part {
    stack().pad_y(Space::Small).of([text(words).typeset(Type::Body).ink(Color::text())])
}

// A call's line, as `line.rs` draws it: a small row, 28pt, with a large icon.
fn call_line(glyph: Lucide, does: &str, on: Part) -> Part {
    across()
        .height(28)
        .gap(Space::Small)
        .typeset(Type::Body)
        .of([icon(glyph).size(IconSize::Large).ink(Color::text_muted()), text(does).flex(Flex::None).ink(Color::text()), on])
}

// A failure line, as `failed_line` in `line.rs` draws it under a call: the crossed circle and a few words in red, then
// the start of what went wrong in a Failure pill, on one line that doesn't wrap.
fn failure_line(what: &str, why: &str) -> Part {
    across().height(28).gap(Space::Small).typeset(Type::Body).of([
        icon(Lucide::CircleX).size(IconSize::Large).ink(Color::error()),
        text(what).flex(Flex::None).ink(Color::error()),
        frame("why", look::pill(PillKind::Failure, why.to_string())),
    ])
}

// All of what went wrong, as an opened call shows it under its failure line: muted code on an inset block.
fn opened_reason(why: &str) -> Part {
    stack()
        .id("opened")
        .pad(Space::Medium)
        .fill(Color::inset())
        .edge(Color::edge())
        .corner(Corner::Card)
        .of([text(why).typeset(Type::Code).ink(Color::text_muted()).width(820)])
}

fn working_line() -> Part {
    across().id("working").height(28).gap(Space::Small).of([
        mark(Signal::Working).size(Size::Inline),
        text("41.3s").typeset(Type::Code).ink(Color::text_muted()),
        text("Trying the request again · 3 of 10 · 503").typeset(Type::Body).ink(Color::text_muted()),
    ])
}

// A turn in which an edit fails, a compaction fails with a long reason, and the agent goes on. Q1 draws each option
// on it.
fn failed_edit() -> Part {
    call_line(Lucide::FilePen, "Edit", frame("file", look::chip(ChipKind::File, ChipSize::Regular, "depot.rs").changed(1, 1)))
}

fn next_search() -> Part {
    call_line(Lucide::Search, "Search", frame("pattern", look::pill(PillKind::Plain, "Aspect::Stop")))
}

// What dictation's status box says, as `status_box.rs` sets it on a desk: an icon, a lead in the text colour and the
// rest muted.
fn status_words(glyph: Lucide, tone: Color, lead: &str, why: &str) -> Part {
    across().flex(Flex::Grow).gap(Space::Small).of([
        icon(glyph).id("glyph").ink(tone),
        across()
            .gap(Space::XSmall)
            .typeset(Type::Body)
            .of([text(lead).flex(Flex::None).ink(Color::text()), text(why).ink(Color::text_muted())]),
    ])
}

fn box_button(says: &str) -> Part {
    frame("button", look::button("button", ButtonKind::Outlined, ControlSize::Small, says.to_string()))
}

// The box: an inset fill with an edge and a card's corners, 12pt in at its start and 8pt at its end, at least 44pt
// tall. No draft pads one side alone, so the 4pt more at its start is an empty box.
fn status_box(width: u16, row: Part) -> Part {
    across()
        .id("box")
        .width(width)
        .height(44)
        .pad(Space::Small)
        .fill(Color::inset())
        .edge(Color::edge())
        .corner(Corner::Card)
        .of([stack().width(4).height(4), row])
}

fn status_box_failed(width: u16, glyph: Lucide, tone: Color) -> Part {
    status_box(
        width,
        across()
            .flex(Flex::Grow)
            .gap(Space::Medium)
            .of([status_words(glyph, tone, "Couldn't download the model:", "Hugging Face answered 404."), box_button("Retry")]),
    )
}

// The box on a Mac whose macOS is too old for dictation, which has nothing to press.
fn status_box_cant_run(width: u16, glyph: Lucide, tone: Color) -> Part {
    status_box(width, status_words(glyph, tone, "Dictation can't run on this Mac.", "It needs macOS 14 or later."))
}

fn status_box_ready(width: u16) -> Part {
    status_box(
        width,
        across().flex(Flex::Grow).gap(Space::Medium).of([
            status_words(Lucide::CircleCheck, Color::done(), "Ready.", "The model is on this Mac, 1.2 GB."),
            box_button("Delete the model"),
        ]),
    )
}

// The box while the model downloads, with its bar: 8pt tall, the text colour over the text colour at 20%.
fn status_box_downloading(width: u16, done: u16) -> Part {
    across().width(width).pad(Space::Small).fill(Color::inset()).edge(Color::edge()).corner(Corner::Card).of([
        stack().width(4).height(4),
        stack().flex(Flex::Grow).gap(Space::Small).of([
            status_words(Lucide::Download, Color::text(), "Downloading the model.", "0.6 of 1.2 GB."),
            across()
                .height(8)
                .fill(Color::text())
                .strength(Strength::Medium)
                .corner(Corner::InlineControl)
                .of([stack().width(done).height(8).fill(Color::text()).corner(Corner::InlineControl)]),
        ]),
    ])
}

// The box in the microphone's card, 354pt wide, where what it says wraps under its lead.
fn status_box_failed_narrow(glyph: Lucide, tone: Color) -> Part {
    across().pad(Space::Small).fill(Color::inset()).edge(Color::edge()).corner(Corner::Card).of([
        stack().width(4).height(4),
        across().flex(Flex::Grow).gap(Space::Medium).of([
            across().flex(Flex::Grow).gap(Space::Small).align(Align::Start).of([
                across().height(22).of([icon(glyph).ink(tone)]),
                stack()
                    .typeset(Type::Body)
                    .of([text("Couldn't download the model:").ink(Color::text()), text("Hugging Face answered 404.").ink(Color::text_muted())]),
            ]),
            box_button("Retry"),
        ]),
    ])
}

// The Dictation setting's name, what it says and its control, as Settings draws them at 966pt.
fn dictation_setting() -> Part {
    across().width(966).justify(Justify::Between).of([
        stack().width(872).gap(Space::XSmall).typeset(Type::Body).of([
            text("Dictation").emphasis(true).ink(Color::text()),
            text("Dictate prompts and written answers by holding Space in their text fields. Prompts also have a microphone button. It needs a model of 1.2 GB, downloaded once, which hears you on this Mac, so nothing you say leaves it. Ask first shows the microphone, and downloads the model once you click it and say so.").ink(Color::text_muted()),
        ]),
        across()
            .height(28)
            .pad_x(Space::Medium)
            .gap(Space::XSmall)
            .edge(Color::control_edge())
            .corner(Corner::Control)
            .typeset(Type::Body)
            .of([text("On").ink(Color::text()), icon(Lucide::ChevronDown).size(IconSize::Small).ink(Color::text_muted())]),
    ])
}

// The card the microphone opens while dictation isn't ready: a card over the rest, 380pt wide.
fn microphone_card(id: &str, says: Part) -> Part {
    holder(id, look::card(CardKind::Over, CardWidth::Regular)).of([text("Dictation").typeset(Type::Body).emphasis(true).ink(Color::text()), says])
}

// Setup's banner at the pane's 598pt, with its two buttons.
fn setup_banner(kind: BannerKind, says: Part) -> Part {
    stack().width(598).of([holder(
        "banner",
        look::banner(kind)
            .answer(look::button("hide", ButtonKind::Borderless, ControlSize::Small, "Hide log"))
            .answer(look::button("again", ButtonKind::Borderless, ControlSize::Small, "Run again")),
    )
    .of([says])])
}

// Add project's banner at the 464pt it has inside the dialog, where its words wrap.
fn add_banner(says: Part) -> Part {
    stack().width(464).of([holder("banner", look::banner(BannerKind::Error)).of([says])])
}

fn download_banner(kind: BannerKind) -> Part {
    holder("banner", look::banner(kind).answer(look::button("retry", ButtonKind::Borderless, ControlSize::Small, "Retry"))).of([words("Couldn't download the model: Hugging Face answered 404.")])
}

// A banner's words with what failed set apart, in medium weight, as Q4's second option has them.
fn headed(what: &str, why: &str) -> Part {
    across()
        .gap(Space::XSmall)
        .align(Align::Start)
        .typeset(Type::Body)
        .of([text(what).flex(Flex::None).emphasis(true).ink(Color::text()), text(why).ink(Color::text())])
}

// The same where the banner is too narrow for one line. No draft sets two weights in one paragraph, so the break is
// set by hand, after the last word the outline measured as fitting the first line.
fn headed_wrapped(what: &str, first: &str, rest: &str) -> Part {
    stack().typeset(Type::Body).of([headed(what, first), text(rest).ink(Color::text())])
}

// A line of the last section's list: a use, the form the rule gives it, whether that's a change, and why.
fn given(name: &str, form: &str, changes: &str, why: &str) -> Part {
    across()
        .gap(Space::Small)
        .align(Align::Start)
        .of([strong(name, 250), body(form, 400), body(changes, 210), body(why, 1000)])
}

pub fn something_went_wrong() -> Board {
    board("Something went wrong").of([
        says("One rule for how the app says a failure, so the next one finds its form without a new design."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            stack().gap(Space::XXLarge).width(1964).of([
                stack().of([section("The proposal, in brief").id("brief").of([
                    says("Six steps in order: the first yes gives a failure its form, and one more question gives its colour."),
                    grid(3).gap(Space::Small).of([
                        th("Asked in order", 430),
                        th("A yes gives", 640),
                        th("Of the eight", 400),
                        asked("1 · Is it still being tried?"),
                        body("The working line says so, muted, with nothing to press.", 640),
                        body("Trying again", 400),
                        asked("2 · Did the agent stop short?"),
                        body("A Stopped card where it stopped, in red, with Retry.", 640),
                        body("A request failed, and six in a row", 400),
                        asked("3 · Did one step fail while the work went on?"),
                        body("A failure line under the step, in red, with nothing to press.", 640),
                        body("A call failed. A compaction failed · Q1", 400),
                        asked("4 · Has what failed a box that says how it stands?"),
                        body("That box says it, as one of the things it says. · Q3", 640),
                        body("Dictation's download · Q3", 400),
                        asked("5 · Can the pane show nothing of what it's for?"),
                        body("The Failed empty pane, as the owner chose: the mark in red, what failed, why, and Try again.", 640),
                        body("None of them. Such as a hub that can't be reached", 400),
                        asked("6 · Otherwise it's about all of a pane or a dialog."),
                        body("A banner across it, with what to do at its end. · Q4", 640),
                        body("Setup failed, and Add project refused", 400),
                        asked("Then: did what was asked for happen?"),
                        body("No: red, with the crossed circle. Yes, with something missing: amber, with the warning sign. · Q2", 640),
                        body("Dictation's download turns red · Q2", 400),
                    ]),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::Small).of([
                            body(
                                "Two of the eight change: a compaction that failed takes the line a failed call has, and dictation's box turns red. Six keep their form, and no component is new. What a question still decides is marked with it.",
                                940,
                            ),
                            body(
                                "Fewer forms is a choice too. Q1's option B says every failure in the chat with a card, and Q3's option B says dictation's with a banner.",
                                940,
                            ),
                        ]),
                        stack().gap(Space::Small).of([
                            body(
                                "The rule stops at Settings' panels. What a panel refuses, such as an MCP server that wasn't added, is red words in the panel, in at least six of the spec's rules. None of the eight uses is one, so the board draws none of them again and changes none. Add project says the same case with a banner, and that difference stays.",
                                940,
                            ),
                            body(
                                "A picture captioned Gallery is the app as it is. Elsewhere the cards, banners, badges, pills and buttons are the app's. A failure line and the block it opens to, the working line, dictation's box and setting, and Q4's words in two weights are drawn by hand to match it, so they may be a point out.",
                                940,
                            ),
                        ]),
                    ]),
                ])]),
                // 1
                section("Every use as it is now").id("now").of([
                    says("The eight as the gallery draws them, each in its place, under a note naming its form."),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        now_use(
                            "use-setup",
                            "1 · Setup failed",
                            screen("setup-failed").id("now-setup").cut(0, 196, 598, 124),
                            note(
                                "now-setup",
                                "A Warning banner: washed amber, with the warning sign, across the pane, under the log and over the composer. Hide log and Run again are at its end.",
                            )
                            .width(598),
                        ),
                        now_use(
                            "use-add",
                            "2 · Add project refused",
                            screen("add-project-failed").id("now-add").cut(404, 536, 512, 204),
                            note(
                                "now-add",
                                "An Error banner: washed red, with the crossed circle, under the address and over the dialog's buttons. It has no button. You pick again and press Add.",
                            )
                            .width(512),
                        ),
                    ]),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        now_use(
                            "use-request",
                            "3 · A request failed",
                            screen("request-failed").id("now-request").cut(0, 212, 880, 160),
                            note(
                                "now-request",
                                "A Stopped card: washed red, with the crossed circle and its heading in red, in the chat where the agent stopped. Retry is at its bottom right.",
                            )
                            .width(700),
                        ),
                        now_use(
                            "use-six",
                            "4 · The same failure six times in a row",
                            screen("request-failed-six-times").id("now-six").cut(0, 340, 880, 250),
                            note(
                                "now-six",
                                "The same card, with a Failure badge of how many times beside its heading. Under its words is a line for each try, the earliest folded, and Retry.",
                            )
                            .width(700),
                        ),
                    ]),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        now_use(
                            "use-retrying",
                            "5 · Trying a request again",
                            screen("retrying").id("now-retrying").cut(0, 140, 880, 76),
                            note(
                                "now-retrying",
                                "Muted words on the working line, after the time and under the last call. It has no colour, no icon and nothing to press, since nothing has failed for good.",
                            )
                            .width(700),
                        ),
                        now_use(
                            "use-compaction",
                            "6 · A compaction failed",
                            screen("compaction-failed").id("now-compaction").cut(0, 505, 880, 76),
                            note(
                                "now-compaction",
                                "Red words alone, after the turn's end. It's the only one of the eight with no icon, and no other failure has its form. There's nothing to press.",
                            )
                            .width(700),
                        ),
                    ]),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        now_use(
                            "use-call",
                            "7 · A call failed",
                            screen("tool-failures").id("now-call").cut(0, 64, 880, 160),
                            note(
                                "now-call",
                                "A red line under the call: the crossed circle, Error, and the first line of why in a Failure pill. The call is open here, so all of why is under the line, in muted text. There's nothing to press.",
                            )
                            .width(700),
                        ),
                        now_use(
                            "use-dictation",
                            "8 · Dictation's model couldn't be downloaded",
                            screen("settings-dictation-failed").id("now-dictation").cut(322, 130, 966, 160),
                            note(
                                "now-dictation",
                                "A status box under the setting: an amber warning sign, what failed, why, and Retry at its end. It's where the setting says how its model stands.",
                            )
                            .width(700),
                        ),
                    ]),
                ]),
                // 2
                section("What they have in common, and where they differ").id("common").of([
                    says("Each use against the questions that decide a failure's form and its colour."),
                    grid(6).id("table").gap(Space::Small).of([
                        th("", 210),
                        th("Is it over?", 150),
                        th("What failed", 320),
                        th("Who can do something, so what it holds", 270),
                        th("Has it a box that says how it stands?", 240),
                        th("Did what was asked for happen, and who asked?", 420),
                        strong("1 · Setup failed", 210),
                        body("Over", 150),
                        body("The setup script. The workspace was made", 320),
                        body("You: Run again", 270),
                        body("No", 240),
                        body("Yes, with things maybe missing. You asked for a workspace", 420),
                        strong("2 · Add project refused", 210),
                        body("Over", 150),
                        body("What you asked the dialog for", 320),
                        body("You: pick again", 270),
                        body("No", 240),
                        body("No. You asked", 420),
                        strong("3 · A request failed", 210),
                        body("Over", 150),
                        body("The agent's request, so it stopped short", 320),
                        body("You: Retry, or another model", 270),
                        body("No", 240),
                        body("No. You asked, with your prompt", 420),
                        strong("4 · Six in a row", 210),
                        body("Over, six times", 150),
                        body("The same request, each time it was tried", 320),
                        body("You: Retry, or another model", 270),
                        body("No", 240),
                        body("No. You asked, with your prompt", 420),
                        strong("5 · Trying again", 210),
                        body("Still being tried", 150),
                        body("Nothing yet", 320),
                        body("The agent, by itself", 270),
                        body("No", 240),
                        body("Not known yet", 420),
                        strong("6 · A compaction failed", 210),
                        body("Over", 150),
                        body("One step. The chat goes on", 320),
                        body("Nobody needs to", 270),
                        body("No", 240),
                        body("No. You asked, or the agent did as its context filled", 420),
                        strong("7 · A call failed", 210),
                        body("Over", 150),
                        body("One step. The agent goes on", 320),
                        body("The agent, in its next step", 270),
                        body("No", 240),
                        body("No. The agent asked", 420),
                        strong("8 · Dictation's download", 210),
                        body("Over", 150),
                        body("What you turned on", 320),
                        body("You: Retry", 270),
                        body("Yes", 240),
                        body("No. You asked, by turning dictation on", 420),
                    ]),
                    across().gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).of([
                            strong("In common", 620),
                            body(
                                "All but the working line say what went wrong first, then why or what it may cost. Where you can do something, it's a button at the end, and where you can't, there's none. Every red one but the compaction has the crossed circle, and both amber ones have the warning sign.",
                                620,
                            ),
                        ]),
                        stack().gap(Space::XSmall).of([
                            strong("Where they differ for a reason", 620),
                            body(
                                "A card is where the agent stopped and waits on you. A line is under one step that failed while the work went on. A box is where a setting already says how it stands. A banner is across a pane or a dialog that it's all about.",
                                620,
                            ),
                        ]),
                        stack().gap(Space::XSmall).of([
                            strong("Where they differ for no reason", 620),
                            body(
                                "A compaction and a call are both one step that failed while the work went on, and they're said two ways. Dictation's download and Add project both didn't happen, and one is amber and one red.",
                                620,
                            ),
                        ]),
                    ]),
                ]),
                // 3
                section("The pattern").id("pattern").of([
                    says("Six forms the app already has, each at its true width, in the order of the rule's steps."),
                    across().id("form-working").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("1 · Is it still being tried? The working line", 560),
                            body(
                                "Where the agent's work shows, since nothing has failed for good. It holds what's being tried, which try of how many, and the last try's status. It has no icon, no colour and nothing to press. Should the request fail for good, a Stopped card takes its place.",
                                560,
                            ),
                        ]),
                        chat_column().of([working_line()]),
                    ]),
                    across().id("form-card").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("2 · Did the agent stop short? A Stopped card", 560),
                            body(
                                "In the chat where it stopped, since the turn ended there and the agent waits on you. It holds the crossed circle and what kind of failure in red, how many times, when a limit resets, why in the CLI's words with its link, each try, and Retry.",
                                560,
                            ),
                        ]),
                        chat_column().of([holder(
                            "p-card",
                            look::card(CardKind::Stopped, CardWidth::Fills).heading(
                                look::card_heading("Usage limit reached")
                                    .mark(Lucide::CircleX)
                                    .after(look::badge(BadgeKind::Failure, "6 times"))
                                    .end("Resets 5:00 PM"),
                            ),
                        )
                        .of([stack().gap(Space::Small).of([
                            across().gap(Space::XSmall).typeset(Type::Body).of([
                                text("You've reached your usage limit. Switch to another model, or manage usage at").flex(Flex::None).ink(Color::text()),
                                across().of([
                                    text("https://example.com/usage").id("p-card-link").flex(Flex::None).ink(Color::link()),
                                    text(", to continue.").flex(Flex::None).ink(Color::text()),
                                ]),
                            ]),
                            across().justify(Justify::Between).align(Align::End).of([
                                across().gap(Space::Small).typeset(Type::Body).of([
                                    icon(Lucide::Terminal).size(IconSize::Large).ink(Color::text_muted()),
                                    text("Run the full test suite").flex(Flex::None).ink(Color::text()),
                                    text("Failed · 2:15 PM").flex(Flex::None).ink(Color::text_muted()),
                                ]),
                                frame("p-card-retry", look::button("p-card-retry", ButtonKind::Edged, ControlSize::Large, "Retry")),
                            ]),
                        ])])]),
                    ]),
                    across().id("form-line").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("3 · Did one step fail while the work went on? A failure line", 560),
                            body(
                                "Under the step, so it shows while the step is closed. It holds the crossed circle and a few words of what failed in red, then the start of why in a Failure pill. Opened, it shows all of why. There's nothing to press, since the work went on. A compaction that failed takes it too, which Q1 asks.",
                                560,
                            ),
                        ]),
                        chat_column().gap(Space::Small).of([
                            stack().of([reuse("p-edit", failed_edit()), reuse("p-edit-failed", failure_line("Error", "String to replace not found in file."))]),
                            reuse("p-compact", failure_line("Couldn't compact", "Not enough messages to compact.")),
                        ]),
                    ]),
                    across().id("form-box").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("4 · Has what failed a box that says how it stands? That box", 560),
                            body(
                                "Where the box is, as one of the things it says, since it already says the rest: downloading, then ready. It holds an icon in the colour, what failed, why, and what to do at its end. It's drawn as it is now. Q3 asks whether this form stays, and Q2 its colour.",
                                560,
                            ),
                        ]),
                        reuse("p-box", status_box_failed(966, Lucide::TriangleAlert, Color::warning())),
                    ]),
                    across().id("form-empty").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("5 · Can the pane show nothing of what it's for? The Failed empty pane", 560),
                            body(
                                "In the pane's middle, in place of what it would show. It holds the mark in red, what failed as its heading, why under it, muted, and what to do, with Try again as the main button. The owner chose it. None of the eight is one, so this is the gallery's picture of a hub that couldn't be reached.",
                                560,
                            ),
                        ]),
                        screen("no-hub").id("p-empty").cut(560, 336, 490, 204),
                    ]),
                    across().id("form-banner").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("6 · Otherwise it's about all of a pane or a dialog. A banner", 560),
                            body(
                                "Across what it's about, next to what you'd do: over the composer in a workspace, over the buttons in a dialog. It holds its kind's icon in the colour, what failed and why in one sentence in the text colour, and what to do as buttons at its end. Q4 asks whether what failed is set apart.",
                                560,
                            ),
                        ]),
                        stack().gap(Space::Small).of([
                            label("Error, at 464pt in Add project, where its words wrap"),
                            reuse(
                                "p-error",
                                add_banner(words("Couldn't add the project: GitHub has no such repository that any connected account can see")),
                            ),
                        ]),
                        stack().gap(Space::Small).of([
                            label("Warning, at 598pt over the composer, with two things to do"),
                            reuse("p-warning", setup_banner(BannerKind::Warning, words("Setup failed, so the agent may find things missing."))),
                        ]),
                    ]),
                    across().id("form-colour").gap(Space::XXLarge).align(Align::Start).of([
                        stack().gap(Space::XSmall).width(560).of([
                            strong("Then: did what was asked for happen? The colour", 560),
                            body(
                                "One question for every form, which Q2 asks. It's about what whoever asked wanted: you, of the app, or the agent, of a call. In the chat, the words that say what failed are in the colour too. Outside it only the icon is, as the owner chose for a banner.",
                                560,
                            ),
                        ]),
                        stack().gap(Space::Small).typeset(Type::Body).of([
                            across().gap(Space::Small).of([
                                icon(Lucide::CircleX).ink(Color::error()),
                                text("No. Red, with the crossed circle: Add project, a request, a call, a compaction, dictation's download.").ink(Color::text()),
                            ]),
                            across().gap(Space::Small).of([
                                icon(Lucide::TriangleAlert).ink(Color::warning()),
                                text("Yes, with something missing that may cost you later. Amber, with the warning sign: setup.").ink(Color::text()),
                            ]),
                            across().gap(Space::Small).of([
                                mark(Signal::Working).size(Size::Inline),
                                text("It's still being tried. No colour: trying again.").ink(Color::text_muted()),
                            ]),
                        ]),
                    ]),
                    part("The rule, tried on four failures outside the eight").id("tried").of([
                        says("The gallery's picture of four failures the brief leaves out, each with what the rule makes of it, and none redrawn."),
                        across().gap(Space::Large).align(Align::Start).of([
                            stack().gap(Space::Small).of([
                                note(
                                    "tried-diagram",
                                    "A diagram that couldn't be drawn. One step failed and the reply went on, so step 3 gives a failure line. It has one.",
                                )
                                .width(540),
                                screen("reply-diagram-not-drawn").id("tried-diagram").cut(0, 220, 540, 32),
                            ]),
                            stack().gap(Space::Small).of([
                                note(
                                    "tried-push",
                                    "Agents that can't push. It's about the whole workspace, so step 6 gives a banner. Nothing was asked for yet and a push would fail later, so it's amber. It has that.",
                                )
                                .width(598),
                                screen("push-refused").id("tried-push").cut(0, 16, 598, 121),
                            ]),
                            stack().gap(Space::Small).of([
                                note(
                                    "tried-mcp",
                                    "An MCP server that wasn't added: red words over the panel's buttons, with no icon. The rule stops at Settings' panels, so it stays as it is.",
                                )
                                .width(400),
                                screen("settings-mcp-refused").id("tried-mcp").cut(338, 618, 400, 36),
                            ]),
                            stack().gap(Space::Small).of([
                                note(
                                    "tried-update",
                                    "An update refused, where the sidebar says how updating stands. Step 4 keeps it there, in red, which it is. The rule gives red the crossed circle, so its warning sign would change. That isn't drawn.",
                                )
                                .width(290),
                                screen("update-refused").id("tried-update").cut(0, 812, 290, 48),
                            ]),
                        ]),
                    ]),
                ]),
                // 4
                section("Every use, redrawn").id("redrawn").of([
                    says("What the rule gives each of the eight and why, with the two that change drawn beside how they are now."),
                    body(
                        "Six keep the form they have, so each is as the first section shows it in its place, and nothing in it is drawn again.",
                        1000,
                    ),
                    stack().id("given").gap(Space::Small).of([
                        given(
                            "1 · Setup failed",
                            "A Warning banner, over the composer",
                            "Unchanged",
                            "It's about the whole workspace, which was made, so it's amber.",
                        ),
                        given(
                            "2 · Add project refused",
                            "An Error banner, over the dialog's buttons",
                            "Unchanged",
                            "It's about all of the dialog, and the project wasn't added, so it's red.",
                        ),
                        given(
                            "3 · A request failed",
                            "A Stopped card, where the agent stopped",
                            "Unchanged",
                            "The agent stopped short there and waits on you.",
                        ),
                        given("4 · Six in a row", "The same card, with a count", "Unchanged", "It's one failure met six times, so it's said once."),
                        given(
                            "5 · Trying again",
                            "The working line",
                            "Unchanged",
                            "Nothing has failed yet. Should the request fail for good, a Stopped card takes its place.",
                        ),
                        given(
                            "6 · A compaction failed",
                            "A failure line, after the turn's end",
                            "Changes, which Q1 asks",
                            "One step failed and the chat went on, as with a call, so it takes the call's line.",
                        ),
                        given("7 · A call failed", "A failure line, under the call", "Unchanged", "One step failed and the agent went on."),
                        given(
                            "8 · Dictation's download",
                            "Its status box, in red",
                            "Changes colour, which Q2 asks",
                            "The box already says how the model stands, which Q3 asks. The dictation you turned on doesn't work, so it's red.",
                        ),
                    ]),
                    stack().id("redrawn-compaction").gap(Space::Small).of([
                        strong("6 · A compaction failed", 880),
                        across().gap(Space::XXLarge).align(Align::Start).of([
                            stack().gap(Space::Small).of([label("Now"), screen("compaction-failed").cut(0, 505, 880, 76)]),
                            stack().gap(Space::Small).of([
                                label("Redrawn, in the chat's column after the turn's end"),
                                chat_column().gap(Space::Large).of([
                                    across().gap(Space::Medium).of([
                                        text("1m, 46s · 2:15 PM").typeset(Type::Detail).ink(Color::text_faint()),
                                        icon(Lucide::Volume2).ink(Color::text_muted()),
                                        icon(Lucide::Copy).ink(Color::text_muted()),
                                    ]),
                                    reuse("r-compact", failure_line("Couldn't compact", "Not enough messages to compact.")),
                                ]),
                                note(
                                    "r-compact.why",
                                    "Changed: the crossed circle and Couldn't compact in red, then why in a Failure pill, as a failed call's line has. A reason longer than the line opens, as Q1 draws. With no reason, the line ends at Couldn't compact.",
                                )
                                .width(700),
                            ]),
                        ]),
                    ]),
                    stack().id("redrawn-dictation").gap(Space::Small).of([
                        strong("8 · Dictation's model couldn't be downloaded", 966),
                        across().gap(Space::XXLarge).align(Align::Start).of([
                            stack().gap(Space::Small).of([label("Now"), screen("settings-dictation-failed").cut(322, 130, 966, 160)]),
                            stack().gap(Space::Small).of([
                                label("Redrawn, under its setting at Settings' 966pt"),
                                stack()
                                    .width(966)
                                    .gap(Space::Medium)
                                    .of([dictation_setting(), reuse("r-box", status_box_failed(966, Lucide::CircleX, Color::error()))]),
                                note(
                                    "r-box.box",
                                    "Changed: the warning sign in amber becomes the crossed circle in red, since the dictation you turned on doesn't work. The box, its words and Retry stay.",
                                )
                                .width(700),
                            ]),
                        ]),
                    ]),
                ]),
            ]),
            stack().gap(Space::XXLarge).width(1450).of([
                across().gap(Space::XXLarge).align(Align::Start).of([
                    question("Q1", "How the chat says a step that failed").width(1098).of([
                        says("Whether a step that failed while the work went on takes one form, a line or a card, or keeps the two it has now."),
                        stack().id("q1-against").gap(Space::Small).of([
                            label("Judged against"),
                            body(
                                "Whether the next failure finds its form from the rule alone, and whether a turn with several failures still reads.",
                                880,
                            ),
                            body(
                                "Each option is drawn on one turn where an edit fails, a compaction fails and the agent goes on, in the chat's 880pt column. The compaction's reason is made up, and at 123 characters it's longer than a line. Option C is how both are now.",
                                880,
                            ),
                        ]),
                        option("q1-line", "A failure line for both").of([
                            chat_column().id("q1-line-turn").of([
                                reuse("q1-line-edit", failed_edit()),
                                reuse("q1-line-edit-failed", failure_line("Error", "String to replace not found in file.")),
                                agent_says("The depot's check is on one line. I'll find every check like it."),
                                reuse(
                                    "q1-line-compact",
                                    failure_line(
                                        "Couldn't compact",
                                        "Error during compaction: the model's API is overloaded. Try again in a few minutes, or start a new chat and carry on there.",
                                    ),
                                ),
                                reuse("q1-line-search", next_search()),
                            ]),
                            label("The compaction's line once it's clicked, opened to all of its reason as a failed call is"),
                            chat_column().id("q1-line-opened").gap(Space::XSmall).of([
                                reuse(
                                    "q1-line-open",
                                    failure_line(
                                        "Couldn't compact",
                                        "Error during compaction: the model's API is overloaded. Try again in a few minutes, or start a new chat and carry on there.",
                                    ),
                                ),
                                reuse(
                                    "q1-line-all",
                                    opened_reason("Error during compaction: the model's API is overloaded. Try again in a few minutes, or start a new chat and carry on there."),
                                ),
                            ]),
                            cost("A reason longer than the line is cut short until the line is opened, and opening is new for a compaction. It changes the spec's rule that a failed compaction is a red line saying why, which records no decision of the owner's.").width(880),
                        ]),
                        option("q1-card", "A Stopped card for both").of([
                            chat_column().id("q1-card-turn").gap(Space::Small).of([
                                reuse("q1-card-edit", failed_edit()),
                                holder(
                                    "q1-card-edit-failed",
                                    look::card(CardKind::Stopped, CardWidth::Fills).heading(look::card_heading("Error").mark(Lucide::CircleX)),
                                )
                                .of([text("String to replace not found in file.").typeset(Type::Body).ink(Color::text())]),
                                agent_says("The depot's check is on one line. I'll find every check like it."),
                                holder(
                                    "q1-card-compact",
                                    look::card(CardKind::Stopped, CardWidth::Fills).heading(look::card_heading("Couldn't compact").mark(Lucide::CircleX)),
                                )
                                .of([
                                    text("Error during compaction: the model's API is overloaded. Try again in a few minutes, or start a new chat and carry on there.")
                                        .typeset(Type::Body)
                                        .ink(Color::text()),
                                ]),
                                reuse("q1-card-search", next_search()),
                            ]),
                            cost("The chat then has one form for a failure, and a long reason wraps. But it runs against the owner's decision that a red card is where the agent stopped short, and here it went on. A turn with several failed calls fills with red cards.").width(880),
                        ]),
                        option("q1-now", "As now: a line for a call, red words for a compaction").of([
                            chat_column().id("q1-now-turn").of([
                                reuse("q1-now-edit", failed_edit()),
                                reuse("q1-now-edit-failed", failure_line("Error", "String to replace not found in file.")),
                                agent_says("The depot's check is on one line. I'll find every check like it."),
                                stack().pad_y(Space::Small).of([
                                    text("Couldn't compact the conversation. Error during compaction: the model's API is overloaded. Try again in a few minutes, or start a new chat and carry on there.")
                                        .typeset(Type::Body)
                                        .ink(Color::error()),
                                ]),
                                reuse("q1-now-search", next_search()),
                            ]),
                            cost("Nothing to build, and a long reason wraps, so all of it shows. But one case is said two ways, and a sentence all in red has no icon to find it by and reads as the agent's words.").width(880),
                        ]),
                        recommend(
                            "q1-line",
                            "A step that failed while the work went on is one case, so it takes one form, and red stays on the few words that say what failed. The app already draws this line for a third failure, a diagram that couldn't be drawn. All of a long reason is a click away, as a call's is.",
                        )
                        .width(880),
                    ]),
                    stack().id("rail").of([rail()]),
                ]),
                question("Q2", "Which colour a failure takes").of([
                    says("What gives a failure its colour: whether what was asked for happened, or whether the work can go on."),
                    stack().id("q2-against").gap(Space::Small).of([
                        label("Judged against"),
                        body("Whether one question gives every failure its colour, in the chat and outside it.", 880),
                        body(
                            "Setup that failed and dictation's box are amber now, and the five others with a colour are red. Each option is drawn where the rules part, each thing in the form it has now. From the top: setup's banner at 598pt, then dictation's box at Settings' 966pt, as a download fails and on a Mac too old to run it. Beside them is the box in the microphone's card. Option B is how all four are now.",
                            880,
                        ),
                    ]),
                    option("q2-asked", "By whether what was asked for happened").of([
                        across().gap(Space::XLarge).align(Align::Start).of([
                            stack().gap(Space::Medium).of([
                                reuse("q2-asked-setup", setup_banner(BannerKind::Warning, words("Setup failed, so the agent may find things missing."))),
                                reuse("q2-asked-box", status_box_failed(966, Lucide::CircleX, Color::error())),
                                reuse("q2-asked-old", status_box_cant_run(966, Lucide::CircleX, Color::error())),
                            ]),
                            microphone_card("q2-asked-card", reuse("q2-asked-narrow", status_box_failed_narrow(Lucide::CircleX, Color::error()))),
                        ]),
                        cost("Every failure dictation's box says turns red, with the crossed circle, and so does the voice's box. A Mac too old for dictation turns red too, though nothing was tried there and nothing can be done. A red icon in a box is a look no failure has now. The spec's rule for the box says nothing of its colour, so no rule changes.").width(880),
                    ]),
                    option("q2-goes-on", "As now: amber when the work can go on without it").of([
                        across().gap(Space::XLarge).align(Align::Start).of([
                            stack().gap(Space::Medium).of([
                                reuse("q2-goes-on-setup", setup_banner(BannerKind::Warning, words("Setup failed, so the agent may find things missing."))),
                                reuse("q2-goes-on-box", status_box_failed(966, Lucide::TriangleAlert, Color::warning())),
                                reuse("q2-goes-on-old", status_box_cant_run(966, Lucide::TriangleAlert, Color::warning())),
                            ]),
                            microphone_card("q2-goes-on-card", reuse("q2-goes-on-narrow", status_box_failed_narrow(Lucide::TriangleAlert, Color::warning()))),
                        ]),
                        cost("Nothing changes. But the work goes on past a failed call and a failed compaction, and both are red. So the rule holds only outside the chat, where Add project's banner is red though you can pick again.").width(880),
                    ]),
                    option("q2-red", "Red for every failure").of([
                        across().gap(Space::XLarge).align(Align::Start).of([
                            stack().gap(Space::Medium).of([
                                reuse("q2-red-setup", setup_banner(BannerKind::Error, words("Setup failed, so the agent may find things missing."))),
                                reuse("q2-red-box", status_box_failed(966, Lucide::CircleX, Color::error())),
                                reuse("q2-red-old", status_box_cant_run(966, Lucide::CircleX, Color::error())),
                            ]),
                            microphone_card("q2-red-card", reuse("q2-red-narrow", status_box_failed_narrow(Lucide::CircleX, Color::error()))),
                        ]),
                        cost("The simplest to say. But setup that failed never blocks, and it reads as loud as a repository that was refused. It runs against the spec's rule for a banner, whose example of a warning is setup that failed. Amber is left for warnings that aren't failures, such as an account using its reserve.").width(880),
                    ]),
                    recommend(
                        "q2-asked",
                        "It's the line the spec already draws between a banner's kinds: Error for what went wrong, Warning for what may cost something later. It gives the same answer in the chat and outside it, and it changes one of the eight.",
                    )
                    .width(880),
                ]),
                question("Q3", "Where dictation's failed download is said").of([
                    says("Whether dictation's failed download is said in the box that says how its model stands, or in a banner."),
                    across().id("q3-against").gap(Space::XLarge).align(Align::Start).of([
                        stack().gap(Space::Small).of([
                            label("Judged against"),
                            body(
                                "Whether the failure reads as the pattern's, and what becomes of the other things the box says and of the microphone's card.",
                                880,
                            ),
                            body(
                                "Each option is drawn in Settings, at 966pt, as the model downloads, as the download fails and once it's ready, from the top. Beside them is the microphone's card, at 380pt, as the download fails. Settings' 966pt is the gallery's 1320pt window, less the 290pt sidebar and 32pt at each side.",
                                880,
                            ),
                            body("All three are in amber, as now, so only the place differs. Q2 asks the colour. Option A is how it is now.", 880),
                        ]),
                        stack()
                            .gap(Space::Small)
                            .of([label("The microphone's card now, as the model downloads"), screen("dictation-not-ready").cut(478, 14, 382, 120)]),
                    ]),
                    option("q3-box", "In its status box, as one of the things the box says").of([
                        across().gap(Space::XLarge).align(Align::Start).of([
                            stack().gap(Space::Medium).of([
                                reuse("q3-box-downloading", status_box_downloading(966, 472)),
                                reuse("q3-box-failed", status_box_failed(966, Lucide::TriangleAlert, Color::warning())),
                                reuse("q3-box-ready", status_box_ready(966)),
                            ]),
                            microphone_card("q3-box-card", reuse("q3-box-narrow", status_box_failed_narrow(Lucide::TriangleAlert, Color::warning()))),
                        ]),
                        cost("Nothing changes. A failure outside the chat is then a banner or a box, by whether what failed has a box. That's the rule's step 4, and one form more.").width(880),
                    ]),
                    option("q3-banner", "In a banner under the setting, while it has failed").of([
                        across().gap(Space::XLarge).align(Align::Start).of([
                            stack().gap(Space::Medium).of([
                                reuse("q3-banner-downloading", status_box_downloading(966, 472)),
                                stack().width(966).of([reuse("q3-banner-failed", download_banner(BannerKind::Warning))]),
                                reuse("q3-banner-ready", status_box_ready(966)),
                            ]),
                            microphone_card("q3-banner-card", reuse("q3-banner-narrow", download_banner(BannerKind::Warning))),
                        ]),
                        cost("One form fewer. But the status moves from a box to a banner as the download fails, and back on Retry. It runs against two of the spec's rules: the box is a status a screen reader says as it changes, and a banner runs across a pane or the window's top, where here it's under one setting and inside a card. The owner's choice in those rules is the banner's wash, which stays.").width(880),
                    ]),
                    option("q3-banners", "In a banner whatever it says, as setup has").of([
                        across().gap(Space::XLarge).align(Align::Start).of([
                            stack().gap(Space::Medium).of([
                                stack().width(966).of([holder("q3-banners-downloading", look::banner(BannerKind::Note)).of([
                                    words("Downloading the model. 0.6 of 1.2 GB."),
                                    across()
                                        .height(8)
                                        .fill(Color::text())
                                        .strength(Strength::Medium)
                                        .corner(Corner::InlineControl)
                                        .of([stack().width(460).height(8).fill(Color::text()).corner(Corner::InlineControl)]),
                                ])]),
                                stack().width(966).of([reuse("q3-banners-failed", download_banner(BannerKind::Warning))]),
                                stack().width(966).of([holder(
                                    "q3-banners-ready",
                                    look::banner(BannerKind::Note).answer(look::button("q3-banners-delete", ButtonKind::Borderless, ControlSize::Small, "Delete the model")),
                                )
                                .of([words("Ready. The model is on this Mac, 1.2 GB.")])]),
                            ]),
                            microphone_card("q3-banners-card", reuse("q3-banners-narrow", download_banner(BannerKind::Warning))),
                        ]),
                        cost("The status stays in one component, as setup's does: a Note banner while it runs, a Warning banner once it fails. But a banner has no bar, so the one drawn is made up, and Ready is a banner that never goes. It runs against the same two rules as option B, for everything the box says.").width(880),
                    ]),
                    recommend(
                        "q3-box",
                        "The box is what the setting says about itself, and that the download failed is one of those things. The voice has a box like it, so step 4 isn't a rule for dictation alone. Options B and C change two rules to save one form.",
                    )
                    .width(880),
                ]),
                question("Q4", "Whether a banner sets what failed apart").options(Arrange::Across).of([
                    says("Whether a banner says what failed and why as one sentence, or sets what failed apart."),
                    stack().id("q4-against").gap(Space::Small).of([
                        label("Judged against"),
                        body(
                            "Whether what failed is found at a glance. Each option is drawn at 464pt in Add project, where the words wrap, and at 598pt over the composer, beside two buttons.",
                            1150,
                        ),
                    ]),
                    option("q4-sentence", "As now: one sentence").of([
                        stack().gap(Space::Medium).of([
                            reuse(
                                "q4-sentence-add",
                                add_banner(words("Couldn't add the project: GitHub has no such repository that any connected account can see")),
                            ),
                            reuse("q4-sentence-setup", setup_banner(BannerKind::Warning, words("Setup failed, so the agent may find things missing."))),
                        ]),
                        cost("Nothing changes. What failed is the sentence's first words, with nothing to set them apart from why, as a card's heading and the box's first words are set apart.").width(598),
                    ]),
                    option("q4-headed", "What failed in medium weight, then why").of([
                        stack().gap(Space::Medium).of([
                            reuse(
                                "q4-headed-add",
                                add_banner(headed_wrapped("Couldn't add the project.", "GitHub has no such repository that", "any connected account can see.")),
                            ),
                            reuse("q4-headed-setup", setup_banner(BannerKind::Warning, headed("Setup failed.", "The agent may find things missing."))),
                        ]),
                        cost("A banner gains a part, and each banner's words are written again in two. It adds to the rule the owner chose for a banner, which has its words in the text colour and says nothing of weight. A note, where nothing failed, would have no heading.").width(598),
                    ]),
                    recommend(
                        "q4-sentence",
                        "It's close. A banner is one line, and what failed already comes first in it. Medium weight makes every banner louder, the amber ones that need nothing done among them.",
                    )
                    .width(880),
                ]),
            ]),
        ]),
        decided(
            "By the owner, from pictures of three ways. The spec marks it Unconfirmed.",
            "A banner is washed in its kind's colour at 9%, with its kind's icon in that colour and its words in the text colour.",
        )
        .name("A banner's wash"),
        decided(
            "By the owner, from six pictures. The spec marks the wash's strength, 9%, Unconfirmed.",
            "A card in the chat that needs you, or where the agent stopped short, is washed in its colour, with its heading in it: amber for a plan to approve, red for a failed request.",
        )
        .name("A coloured card in the chat"),
        decided(
            "By the owner, from pictures of three ways and keeping it as it was. The spec marks it Unconfirmed.",
            "A pane that can't show what it's for is laid out as an empty one, with the mark in red, what went wrong as its heading, why under it, and Try again.",
        )
        .name("A pane that can't show what it's for"),
    ])
}
