// Actions by the agent, the answers and news it receives, and what each chip opens.
use board::prelude::*;

fn chat(width: u16) -> Part {
    stack().width(width).pad(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text())
}

fn read() -> Part {
    frame(
        "read",
        transcript::call_line("read", Lucide::FileText, "Read 1 image").chip(look::chip(ChipKind::File, ChipSize::Regular, "preview.png")),
    )
}

fn proposed() -> Part {
    frame(
        "proposed",
        transcript::call_line("proposed", Lucide::MessageSquarePlus, "Proposed")
            .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Sidebar layout"))
            .note("Chose B, Narrow list")
            .opens(false),
    )
}

fn ended() -> Part {
    frame(
        "ended",
        transcript::on_boards::incoming(
            Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Layout review").doing(Signal::Idle, Work::NoPr)),
            "finished its turn",
            None,
            None,
        ),
    )
}

fn exchange(width: u16) -> Part {
    chat(width).id("exchange").of([
        frame("prompt", transcript::on_boards::yours("Can you check the layout on a small screen?")),
        proposed(),
        frame(
            "yours",
            transcript::on_boards::incoming(None, "You answered", Some(look::chip(ChipKind::Proposal, ChipSize::Regular, "Sidebar layout")), Some("B · Narrow list")),
        ),
        read(),
        frame(
            "news",
            transcript::on_boards::incoming(
                Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Layout review").doing(Signal::Idle, Work::NoPr)),
                "proposed",
                None,
                Some("Preview size"),
            ),
        ),
        frame(
            "sent",
            transcript::call_line("sent", Lucide::Reply, "Answered")
                .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Preview size"))
                .note("Chose A, Fit to window"),
        ),
        ended(),
    ])
}

fn from_another(width: u16) -> Part {
    chat(width).id("other").of([
        proposed(),
        frame(
            "received",
            transcript::on_boards::incoming(
                Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Layout review").doing(Signal::Idle, Work::NoPr)),
                "answered",
                Some(look::chip(ChipKind::Proposal, ChipSize::Regular, "Sidebar layout")),
                Some("B · Narrow list"),
            ),
        ),
        ended(),
        read(),
    ])
}

fn revisions(width: u16) -> Part {
    chat(width).id("revisions").of([
        frame(
            "replied",
            transcript::on_boards::incoming(
                None,
                "You replied to",
                Some(look::chip(ChipKind::Proposal, ChipSize::Regular, "Keyboard shortcuts")),
                Some("Note only, in revision 1"),
            ),
        ),
        frame(
            "revised",
            transcript::call_line("revised", Lucide::Pencil, "Revised")
                .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Keyboard shortcuts"))
                .note("Revision 2 · 2 options · withdrawn")
                .opens(false),
        ),
        frame(
            "withdrew",
            transcript::call_line("withdrew", Lucide::MessageSquareX, "Withdrew")
                .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Keyboard shortcuts"))
                .note("That shortcut is already taken.")
                .opens(false),
        ),
    ])
}

fn links(width: u16) -> Part {
    chat(width).id("links").of([
        frame(
            "start",
            transcript::call_line("start", Lucide::MessagesSquare, "Started")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Layout review").doing(Signal::Working, Work::NoPr))
                .summary("Check the narrowest window."),
        ),
        frame(
            "source",
            transcript::call_line("source", Lucide::FileText, "Read 18 lines").chip(look::chip(ChipKind::File, ChipSize::Regular, "sidebar.rs").lines(12, Some(29))),
        ),
        frame(
            "edit",
            transcript::call_line("edit", Lucide::FilePen, "Edit").chip(look::chip(ChipKind::File, ChipSize::Regular, "sidebar.rs").changed(6, 2)),
        ),
    ])
}

fn labelled(label: &str, sample: Part) -> Part {
    stack().gap(Space::Small).of([text(label).canvas(Canvas::Label).ink(Color::text_muted()), sample])
}

fn examples(width: u16) -> Part {
    stack().id("examples").pad(Space::Medium).gap(Space::Large).fill(Color::inset()).of([
        labelled("You answer one proposal and the agent answers another", exchange(width)),
        labelled("Another chat answers", reuse("reply", from_another(width))),
        labelled("A note and a revision", revisions(width)),
        labelled("Opening a chat or a file", links(width)),
    ])
}

fn on_phone(_: Combination, _: Width) -> Part {
    examples(362)
}

fn direction() -> Part {
    section("Who did what").id("direction").of([
        says("The agent’s actions start with an icon and a verb. A short line in the margin marks each answer or update the agent receives, including all the lines it wraps onto."),
        across()
            .gap(Space::XXLarge)
            .align(Align::Start)
            .of([reuse("desktop", examples(560)), each([Combination::PHONE]).down([Width::Compact]).draws(on_phone)]),
    ])
}

fn destinations() -> Part {
    section("What a click does").id("destinations").width(1410).of([
        says("A chip opens what it names. The rest of a row with details expands or collapses them in the chat."),
        stack().of([
            explained("Proposed", "The title opens the proposal. The agent’s action has an icon even though this row has no inline details."),
            explained(
                "You answered",
                "Your reply starts with You. When another chat answers, its chip comes first. You can open either the chat or the proposal from its chip. If the sender is a chat whose name is unavailable, say “Another chat”.",
            ),
            explained(
                "Answered",
                "In the chat that sent an answer, the proposal title still opens its tab. The rest of the row expands to the input and output of the call.",
            ),
            explained("Started", "The chat name opens that chat. Click the rest of the row to see the prompt and result here."),
            explained(
                "Read 1 image",
                "The row shows the image the agent saw. Click that image to enlarge it. On desktop the filename opens the file as it is now, even if it has changed since the call.",
            ),
            explained(
                "Under the pointer",
                "Over a chip, highlight just the chip. Over a line with details, show the row highlight and chevron. A line without details gets neither.",
            ),
            explained("No chip", "Keep Open when it’s the only way to a tab, such as a subagent’s work on a line without a chip."),
            explained(
                "Unavailable link",
                "Keep the broken link mark. Explain why the destination is unavailable. Clicking the chip still leaves the row alone.",
            ),
            explained(
                "Delivery",
                "An incoming update stays faint until the agent reads it. Keep the explanation if the agent stops before it reads one.",
            ),
        ]),
    ])
}

fn screens() -> Part {
    section("In the app").id("screens").of([
        says("The chip replaces Open wherever both go to the same destination. This includes the compact arrow on a phone. The gallery below shows the screens that use this pattern."),
        grid(3).gap(Space::XXLarge).of([
            part("Proposal and response").of([screen("proposal-answered").window(), screen("phone/proposal-line")]),
            part("Another chat answers").of([screen("answered-a-proposal").window(), screen("phone/answered-a-proposal")]),
            part("Sending the answer").of([screen("answering-a-proposal").window(), screen("phone/answering-a-proposal")]),
            part("Reading an image").of([screen("tool-read-image").window()]),
            part("Reading and editing files").of([screen("tool-files").window()]),
            part("Starting a chat").of([screen("started-chat").window(), screen("phone/started-chat")]),
            part("A subagent’s work").of([screen("tool-subagent").window(), screen("phone/subagent-line")]),
            part("News from another chat").of([screen("following-chat").window(), screen("phone/following-chat")]),
            part("Links in a reply").of([screen("roundhouse-links").window(), screen("reply-file-chip").window()]),
            part("Revising and withdrawing").of([screen("proposal-revised-line").window(), screen("proposal-withdrawn-line").window()]),
            part("Searching a folder").of([screen("tool-search").window()]),
            part("Websites and tools").of([screen("tool-web").window(), screen("tool-any").window()]),
        ]),
    ])
}

pub fn transcript_chips() -> Board {
    board("Chips in the chat").status(Status::Ready).of([
        says("See what the agent did and what it heard. Open a destination from its chip and inspect a call in the chat."),
        direction(),
        destinations(),
        screens(),
    ])
}
