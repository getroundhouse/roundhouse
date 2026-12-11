// Agents working together: what an agent starts and sends, as the app would show it, in a chat giving direction and in
// one receiving it, in the queue and on a phone, as the guide's page of that name describes it. What's decided is
// built as the app would draw it, in the `on_boards` of `look` and `transcript`, until the feature is.

use board::prelude::*;

// What a row of an option's drawing shows.
fn case(words: &str) -> Part {
    text(words).typeset(Type::Detail).ink(Color::text_faint())
}

// The calls of a chat giving direction, `width` wide, each chip with the mark the sidebar and a chat's tab show, as O2 and O4
// decided.
fn calls(width: u16) -> Part {
    stack().id("call-lines").width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text()).of([
        case("Starting a workspace"),
        frame(
            "start-workspace",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("start-workspace", Lucide::AppWindow, "Started")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::SettingUp, Work::NoPr, "Move the JSON parser")))
                    .summary("Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else.")
                    .action(transcript::on_boards::open("open-workspace")),
            ),
        ),
        case("Starting a chat in this workspace"),
        frame(
            "start-chat",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("start-chat", Lucide::MessagesSquare, "Started")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Review the parsers")))
                    .summary("Codex · Review what changed in the four parsers, and send what you find to their chats.")
                    .action(transcript::on_boards::open("open-chat")),
            ),
        ),
        case("Sending a chat a prompt"),
        frame(
            "message",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("message", Lucide::MessagesSquare, "Message")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Failed, Work::NoPr, "Move the TOML parser")))
                    .summary("Keep the old error's name as an alias until the CLI moves too.")
                    .action(transcript::on_boards::open("open-message")),
            ),
        ),
        case("Following a chat for one of its turns"),
        frame(
            "follow-turn",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("follow-turn", Lucide::Bell, "Following")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the JSON parser")))
                    .note("until its turn ends")
                    .action(transcript::on_boards::open("open-follow-turn")),
            ),
        ),
        case("Following a chat until it's cancelled"),
        frame(
            "follow-on",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("follow-on", Lucide::Bell, "Following")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Review the parsers")))
                    .note("until it's cancelled")
                    .action(transcript::on_boards::open("open-follow-on")),
            ),
        ),
        case("Cancelling it"),
        frame(
            "unfollow",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("unfollow", Lucide::BellOff, "Stopped following")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Review the parsers")))
                    .action(transcript::on_boards::open("open-unfollow")),
            ),
        ),
        case("Answering a chat's question"),
        frame(
            "answer",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Move the YAML parser")))
                    .summary("Chose Split it in two")
                    .action(transcript::on_boards::open("open-answer")),
            ),
        ),
        case("Stopping a chat's turn"),
        frame(
            "stop",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("stop", Lucide::MessagesSquare, "Stopped")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Review the parsers")))
                    .action(transcript::on_boards::open("open-stopped")),
            ),
        ),
        case("Closing a chat, which stops its agent"),
        frame(
            "close",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("close", Lucide::MessagesSquare, "Closed")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Review the parsers")))
                    .action(transcript::on_boards::open("open-closed")),
            ),
        ),
        case("Archiving a workspace, whose branch and chats are kept"),
        frame(
            "archive",
            transcript::on_boards::in_two_rows_when_compact(transcript::call_line("archive", Lucide::AppWindow, "Archived").chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::Merged, "Move the JSON parser")))),
        ),
    ])
}

// An agent's reply, as the transcript sets a paragraph of one.
fn reply(words: &str) -> Part {
    text(words).typeset(Type::Body).ink(Color::text())
}

// A chat receiving direction, `width` wide, with the prompts another chat sent it: its brief, then the agent's reply, a
// prompt you sent, another reply, and a shorter prompt from the other chat, so it's seen beside one of yours.
fn conversation(width: u16, brief: Part, later: Part) -> Part {
    stack()
        .id("conversation")
        .width(width)
        .pad_x(Space::Small)
        .gap(Space::Small)
        .fill(Color::pane())
        .ink(Color::text())
        .of([
            brief,
            reply("I'll move the JSON parser's errors first, then fix its tests."),
            frame("yours", transcript::on_boards::yours("Keep the old error's name as an alias for now.")),
            reply("The old name stays as an alias. The tests pass, and the pull request is open."),
            later,
        ])
}

// In an outlined bubble at the right, with who sent it as its first line, at its right, as O3 decided.
fn prompts_with_who_inside_outlined(width: u16) -> Part {
    conversation(
        width,
        frame(
            "brief",
            transcript::on_boards::outlined_bubble_with_who_inside(
                look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the parsers"),
                "Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else. Done means its tests pass and its pull request is open.",
            ),
        ),
        frame(
            "later",
            transcript::on_boards::outlined_bubble_with_who_inside(
                look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the parsers"),
                "The CLI moves in a separate workspace, so drop the alias once your tests pass.",
            ),
        ),
    )
}

// What the hub tells a chat giving direction, `width` wide, each as a line built from what the hub records, as O5
// decided.
fn what_the_hub_tells(width: u16) -> Part {
    stack().id("hub-lines").width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text()).of([
        case("As a chat it follows finishes"),
        frame(
            "finished",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("finished", Lucide::MessagesSquare, "Finished")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::Open, "Move the JSON parser")))
                    .summary("The old name stays as an alias. The tests pass, and the pull request is open.")
                    .action(transcript::on_boards::open("open-finished")),
            ),
        ),
        case("As one asks a question"),
        frame(
            "asked",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("asked", Lucide::MessagesSquare, "Asked")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Move the YAML parser")))
                    .summary("Should the YAML parser's errors stay one type, or split in two?")
                    .action(transcript::on_boards::open("open-asked")),
            ),
        ),
        case("As one makes a proposal"),
        frame(
            "proposed",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("proposed", Lucide::MessagesSquare, "Proposed")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Move the YAML parser")))
                    .summary("Splitting the YAML parser's errors")
                    .action(transcript::on_boards::open("open-proposed")),
            ),
        ),
        case("As one fails"),
        frame(
            "failed",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("failed", Lucide::MessagesSquare, "Failed")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Failed, Work::NoPr, "Move the TOML parser")))
                    .summary("The agent exited before its turn ended.")
                    .action(transcript::on_boards::open("open-failed")),
            ),
        ),
    ])
}

// A chat giving direction, `width` wide, as another chat's question comes, and its agent answers it.
fn answering_a_question(width: u16) -> Part {
    stack().id("round-trip").width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text()).of([
        frame(
            "asked",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("asked", Lucide::MessagesSquare, "Asked")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Idle, Work::NoPr, "Move the YAML parser")))
                    .summary("Should the YAML parser's errors stay one type, or split in two?")
                    .action(transcript::on_boards::open("open-asked")),
            ),
        ),
        reply("Split in two, so a file that can't be read isn't taken for one that can't be parsed."),
        frame(
            "answer",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the YAML parser")))
                    .summary("Split in two")
                    .action(transcript::on_boards::open("open-answer")),
            ),
        ),
    ])
}

// A question a chat receiving direction asked and a proposal it made, once the chat giving it has answered them, with Answered by
// and the answering chat's chip after each answer, as O6 decided, `width` wide.
fn answered_by_words(width: u16) -> Part {
    stack().width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text()).of([
        case("A question it asked"),
        frame(
            "its-question",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("its-question", Lucide::MessageCircleQuestionMark, "Asked")
                    .badge(look::badge(BadgeKind::Plain, "Errors"))
                    .summary("Split in two")
                    .note("·\u{a0}answered by")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the parsers"))),
            ),
        ),
        case("A proposal it made"),
        frame(
            "its-proposal",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("its-proposal", Lucide::Split, "Answered")
                    .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Splitting the errors"))
                    .note("Chose A, Split in two")
                    .note("·\u{a0}by")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the parsers")))
                    .action(transcript::on_boards::open("open-proposal")),
            ),
        ),
        case("A proposal it made, answered with a note"),
        frame(
            "its-proposal-noted",
            transcript::on_boards::in_two_rows_when_compact(
                transcript::call_line("its-proposal-noted", Lucide::Split, "Answered")
                    .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Splitting the errors"))
                    .note("Chose A, Split in two · with a note")
                    .note("·\u{a0}by")
                    .chip(look::on_boards::shrinking(look::on_boards::chip_with_signal(Signal::Working, Work::NoPr, "Move the parsers")))
                    .action(transcript::on_boards::open("open-proposal-noted")),
            ),
        ),
    ])
}

// What's decided, for a phone in a compact layout: the column the transcript has there.
fn on_a_phone(_: Combination, _: Width) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        stack().gap(Space::Medium).of([case("Giving direction: its calls"), calls(362)]),
        stack().gap(Space::Medium).of([
            case("Giving direction: what the hub tells it"),
            what_the_hub_tells(362),
            case("Giving direction: answering another chat's question"),
            reuse("answering", answering_a_question(362)),
        ]),
        stack()
            .gap(Space::Medium)
            .of([case("Receiving direction: a prompt from another chat"), prompts_with_who_inside_outlined(362)]),
        stack()
            .gap(Space::Medium)
            .of([case("Receiving direction: its question and proposal, answered by another chat"), answered_by_words(362)]),
    ])
}

pub fn agents_working_together() -> Board {
    board("Agents working together").status(Status::Ready).of([
        says("What an agent starts, and what it sends, as the app would show them. The sidebar and a chat's tabs show a workspace or chat an agent started as they show any other, as O1 decided, so they aren't drawn. O1 to O9 are the decisions #556 records."),
        section("Giving direction").id("giving").of([
            says("A chat whose agent starts workspaces and chats, sends them prompts, answers their questions and stops them, and hears from the hub how the ones it follows go, drawn by the transcript's and look's code. Any chat can give direction and receive it."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Its calls").of([
                    says("Each call as O2 and O4 decided, and following as O9 decided. The line's icon, a window for a workspace, two speech bubbles for a chat and a bell for following, is one the app doesn't use yet. Working is the mark moving, so in a still picture it looks like waiting, a failure turns its centre red, and a workspace's mark takes its pull request's colour."),
                    calls(776),
                ]),
                part("What the hub tells it").of([
                    says("Each of the hub's prompts as O5 decided, which come only to a chat that follows the other, as O9 decided. A proposal is told as a question is, with Proposed, as the proposing chat's line says. What the hub's prompt holds for the agent, such as the finished chat's last reply, isn't decided."),
                    what_the_hub_tells(776),
                ]),
                part("Answering another chat's question").of([
                    says("The hub tells of the question, as O5 decided, and the agent's answer is a call, as O2 and O4 decided."),
                    reuse("answering", answering_a_question(776)),
                ]),
            ]),
        ]),
        across().align(Align::Start).gap(Space::XXLarge).of([
            section("Receiving direction").id("receiving").of([
                says("A chat whose prompts, or answers to its questions, come from another chat's agent, drawn by the transcript's and look's code."),
                across().align(Align::Start).gap(Space::XXLarge).of([
                    part("Prompts from another chat").of([
                        says("Its brief, and a later prompt, as O3 decided, among the agent's replies and a prompt you sent."),
                        prompts_with_who_inside_outlined(776),
                    ]),
                    part("Its question and proposal, answered by another chat").of([says("The lines they leave once another chat's agent has answered them, as O6 decided."), answered_by_words(776)]),
                ]),
            ]),
            section("In the queue").id("queue").of([
                says("An agent that sends a chat a prompt steers it or queues it, as you choose with Enter or Cmd-Enter. What the hub tells a chat is sent at once, as a proposal's answer is, so it steers the agent at its next chance. It's kept in the queue first, so a restart of the hub doesn't lose it, and waits there only while the queue is held, as after you stop the chat. It's drawn held, as after you stop the chat, which is when the hub's line waits there, with each as it shows while it waits: another chat's with From, its chip and its text, and the hub's as its line. You can remove either or send it now, as you can any queued prompt, but only yours can be changed."),
                screen("queue-held").built("from-chats"),
            ]),
        ]),
        section("On a phone").id("phone").of([
            says("What's decided, drawn by the same code for a phone in a compact layout, in the column the transcript has there, with a line's Open only its arrow and a chip that gives way, as O7 decided, and what follows what a line names on the rows under it, as O8 decided."),
            each([Combination::PHONE]).down([Width::Compact]).draws(on_a_phone),
        ]),
    ])
}
