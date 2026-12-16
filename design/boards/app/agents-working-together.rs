// Agents working together: what an agent starts and sends, as the app would show it, in a chat giving direction and in
// one receiving it, in one following, in a reply and in the queue, each at a desk and on a phone, as the guide's page of
// that name describes it. What's decided and not yet in the app is built as the app would draw it, in the `on_boards` of
// `look` and `transcript`, until the feature is. A following chat's window and the queue are gallery screens, and the
// rings and the box the queue is cut to are written by hand, which no test checks.

use board::prelude::*;

// What a case of a drawing shows.
fn case(words: &str) -> Part {
    text(words).canvas(Canvas::Label).ink(Color::text_muted())
}

// A case: what it shows, over what's drawn of it.
fn labelled(words: &str, drawn: Part) -> Part {
    stack().gap(Space::Small).of([case(words), drawn])
}

// Cases one under another, with room between them so each reads as one.
fn cases() -> Part {
    stack().gap(Space::XXLarge)
}

// A drawing at a desk, with the same drawn for a phone in a compact layout beside it.
fn and_on_a_phone(desk: Part, phone: Part) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([desk, phone])
}

fn phone(drawn: fn(Combination, Width) -> Part) -> Part {
    each([Combination::PHONE]).down([Width::Compact]).draws(drawn)
}

// A stretch of a chat, `width` wide, as the transcript sets it.
fn chat(width: u16) -> Part {
    stack().width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text())
}

// The calls of a chat giving direction, `width` wide, each chip with the mark the sidebar and a chat's tab show, as O2 and O4
// decided.
fn calls(width: u16) -> Part {
    cases().id("call-lines").of([
        labelled(
            "Starting a workspace",
            chat(width).of([frame(
                "start-workspace",
                transcript::call_line("start-workspace", Lucide::AppWindow, "Started")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::SettingUp, Work::NoPr))
                    .summary("Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else."),
            )]),
        ),
        labelled(
            "Starting a chat in this workspace",
            chat(width).of([frame(
                "start-chat",
                transcript::call_line("start-chat", Lucide::MessagesSquare, "Started")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr))
                    .summary("Codex · Review what changed in the four parsers, and send what you find to their chats."),
            )]),
        ),
        labelled(
            "Sending a chat a prompt",
            chat(width).of([frame(
                "message",
                transcript::call_line("message", Lucide::MessagesSquare, "Message")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the TOML parser").doing(Signal::Failed, Work::NoPr))
                    .summary("Keep the old error's name as an alias until the CLI moves too."),
            )]),
        ),
        labelled(
            "Following a chat",
            chat(width).of([frame(
                "follow-on",
                transcript::call_line("follow-on", Lucide::Bell, "Following").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr)),
            )]),
        ),
        labelled(
            "Cancelling it",
            chat(width).of([frame(
                "unfollow",
                transcript::call_line("unfollow", Lucide::BellOff, "Stopped following").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
            )]),
        ),
        labelled(
            "Answering a chat's question",
            chat(width).of([frame(
                "answer",
                transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                    .summary("Chose Split it in two"),
            )]),
        ),
        labelled(
            "Stopping a chat's turn",
            chat(width).of([frame(
                "stop",
                transcript::call_line("stop", Lucide::MessagesSquare, "Stopped").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
            )]),
        ),
        labelled(
            "Closing a chat, which stops its agent",
            chat(width).of([frame(
                "close",
                transcript::call_line("close", Lucide::MessagesSquare, "Closed").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
            )]),
        ),
        labelled(
            "Archiving a workspace, whose branch and chats are kept",
            chat(width).of([frame(
                "archive",
                transcript::call_line("archive", Lucide::AppWindow, "Archived").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::Idle, Work::Merged)),
            )]),
        ),
    ])
}

fn changes(width: u16) -> Part {
    cases().id("changes").of([
        labelled(
            "Renaming a workspace",
            chat(width).of([frame(
                "rename-workspace",
                transcript::call_line("rename-workspace", Lucide::AppWindow, "Renamed").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Parser errors").doing(Signal::Working, Work::NoPr)),
            )]),
        ),
        labelled(
            "Renaming a chat",
            chat(width).of([frame(
                "rename-chat",
                transcript::call_line("rename-chat", Lucide::MessagesSquare, "Renamed").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
            )]),
        ),
        labelled(
            "Changing a chat’s model, effort and mode",
            chat(width).of([frame(
                "change-chat",
                transcript::call_line("change-chat", Lucide::MessagesSquare, "Changed")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                    .summary("gpt-5.5 · high · plan"),
            )]),
        ),
        labelled(
            "Reopening a chat",
            chat(width).of([frame(
                "reopen-chat",
                transcript::call_line("reopen-chat", Lucide::MessagesSquare, "Reopened").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
            )]),
        ),
        labelled(
            "Restoring a workspace while setup runs",
            chat(width).of([frame(
                "restore-workspace",
                transcript::call_line("restore-workspace", Lucide::AppWindow, "Restored").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Parser errors").doing(Signal::SettingUp, Work::NoPr)),
            )]),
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
    chat(width).id("conversation").of([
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
            transcript::on_boards::from_a_chat(
                look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr),
                "Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else. Done means its tests pass and its pull request is open.",
            ),
        ),
        frame(
            "later",
            transcript::on_boards::from_a_chat(
                look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr),
                "The CLI moves in a separate workspace, so drop the alias once your tests pass.",
            ),
        ),
    )
}

fn news(id: &'static str, chat: &'static str, signal: Signal, work: Work, verb: &'static str, detail: Option<&'static str>) -> Part {
    frame(
        id,
        transcript::on_boards::incoming(Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, chat).doing(signal, work)), verb, None, detail),
    )
}

// What the hub tells a chat giving direction, `width` wide, each as a line built from what the hub records, as O5
// decided.
fn what_the_hub_tells(width: u16) -> Part {
    cases().id("hub-lines").of([
        labelled(
            "When a turn ends",
            chat(width).of([news("finished", "Move the JSON parser", Signal::Idle, Work::Open, "finished its turn", None)]),
        ),
        labelled(
            "When a turn ends with work still running",
            chat(width).of([news(
                "turn-background",
                "Move the JSON parser",
                Signal::Working,
                Work::Open,
                "finished its turn",
                Some("2 commands still running"),
            )]),
        ),
        labelled(
            "As one asks a question",
            chat(width).of([news(
                "asked",
                "Move the YAML parser",
                Signal::Idle,
                Work::NoPr,
                "asked",
                Some("Should the YAML parser's errors stay one type, or split in two?"),
            )]),
        ),
        labelled(
            "As one makes a proposal",
            chat(width).of([news(
                "proposed",
                "Move the YAML parser",
                Signal::Idle,
                Work::NoPr,
                "proposed",
                Some("Splitting the YAML parser's errors"),
            )]),
        ),
        labelled(
            "As one fails",
            chat(width).of([news(
                "failed",
                "Move the TOML parser",
                Signal::Failed,
                Work::NoPr,
                "failed",
                Some("The agent exited before its turn ended."),
            )]),
        ),
        labelled(
            "When the chat closes",
            chat(width).of([news("chat-closed", "Review the parsers", Signal::Idle, Work::NoPr, "closed", Some("Stopped following"))]),
        ),
        labelled(
            "When its workspace is archived",
            chat(width).of([news(
                "workspace-archived",
                "Review the parsers",
                Signal::Idle,
                Work::NoPr,
                "can no longer be followed",
                Some("Workspace archived"),
            )]),
        ),
    ])
}

// A chat giving direction, `width` wide, as another chat's question comes, and its agent answers it.
fn answering_a_question(width: u16) -> Part {
    chat(width).id("round-trip").of([
        news(
            "asked",
            "Move the YAML parser",
            Signal::Idle,
            Work::NoPr,
            "asked",
            Some("Should the YAML parser's errors stay one type, or split in two?"),
        ),
        reply("Split in two, so a file that can't be read isn't taken for one that can't be parsed."),
        frame(
            "answer",
            transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Working, Work::NoPr))
                .summary("Split in two"),
        ),
    ])
}

fn proposal_reply(width: u16, id: &'static str, verb: &'static str, proposal: &'static str, summary: &'static str) -> Part {
    chat(width).of([frame(
        id,
        transcript::call_line(id, Lucide::Reply, verb)
            .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, proposal))
            .note(summary),
    )])
}

fn answering_a_proposal(width: u16) -> Part {
    cases().id("proposal-answers").of([
        labelled(
            "Choosing an option",
            proposal_reply(width, "answer-proposal", "Answered", "Splitting the errors", "Chose A, Split in two"),
        ),
        labelled(
            "Choosing with a note",
            proposal_reply(width, "answer-proposal-noted", "Answered", "Splitting the errors", "Chose A, Split in two · with a note"),
        ),
        labelled(
            "Writing an answer",
            proposal_reply(width, "answer-proposal-written", "Answered", "Splitting the errors", "Written answer"),
        ),
        labelled(
            "A choice, a written answer and a note",
            proposal_reply(width, "answer-proposal-part", "Answered", "Build reports", "2 of 3 questions · with a note"),
        ),
        labelled("Sending just a note", proposal_reply(width, "reply-proposal", "Replied", "Build reports", "Note only")),
    ])
}

fn received(id: &'static str, chat: &'static str, verb: &'static str, title: &'static str, detail: &'static str) -> Part {
    frame(
        id,
        transcript::on_boards::incoming(
            Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, chat).doing(Signal::Working, Work::NoPr)),
            verb,
            Some(look::chip(ChipKind::Proposal, ChipSize::Regular, title)),
            Some(detail),
        ),
    )
}

// A reply to a proposal arrives as its own update. An answer to a question stays on the question’s line.
fn answered_by_words(width: u16) -> Part {
    cases().id("answered-by").of([
        labelled(
            "A question it asked",
            chat(width).of([frame(
                "its-question",
                transcript::call_line("its-question", Lucide::MessageCircleQuestionMark, "Asked")
                    .badge(look::badge(BadgeKind::Plain, "Errors"))
                    .summary("Split in two")
                    .set_apart("answered by")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr)),
            )]),
        ),
        labelled(
            "A proposal it made",
            chat(width).of([received("its-proposal", "Move the parsers", "answered", "Splitting the errors", "A · Split in two")]),
        ),
        labelled(
            "A proposal it made, answered with a note",
            chat(width).of([received("its-proposal-noted", "Move the parsers", "answered", "Splitting the errors", "A · Split in two · with a note")]),
        ),
        labelled(
            "Another chat answered two questions and left a note",
            chat(width).of([received("its-proposal-part", "Release planning", "answered", "Build reports", "2 of 3 questions · with a note")]),
        )
        .id("partial-answer"),
        labelled(
            "Another chat sent just a note",
            chat(width).of([received("its-proposal-note", "Release planning", "replied to", "Build reports", "Note only")]),
        )
        .id("just-a-note"),
    ])
}

// A chat following another chat, `width` wide, with the chat named by its chip on its line, as O10 decided.
fn followed_chat(width: u16) -> Part {
    chat(width).id("followed-chat").of([frame(
        "chat-line",
        transcript::follow_line("chat-line", "").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr)),
    )])
}

fn followed_chat_on_a_phone(_: Combination, _: Width) -> Part {
    followed_chat(362)
}

// A chat that needs the person’s attention, with the reason after its name.
fn waiting_for_you(width: u16) -> Part {
    cases().id("waiting").of([
        labelled(
            "For its plan to be approved",
            chat(width).of([news(
                "plan",
                "Move the YAML parser",
                Signal::Idle,
                Work::NoPr,
                "is waiting for you",
                Some("to approve its plan, Split the YAML parser's errors in two"),
            )]),
        ),
        labelled(
            "To run a command",
            chat(width).of([news(
                "command",
                "Release the parsers",
                Signal::Idle,
                Work::Open,
                "is waiting for you",
                Some("to run cargo publish -p parsers --dry-run"),
            )]),
        ),
        labelled(
            "To reach the network",
            chat(width).of([news(
                "network",
                "Update the lockfile",
                Signal::Idle,
                Work::NoPr,
                "is waiting for you",
                Some("to let it reach crates.io"),
            )]),
        ),
        labelled(
            "To reach a file",
            chat(width).of([news(
                "file",
                "Update the lockfile",
                Signal::Idle,
                Work::NoPr,
                "is waiting for you",
                Some("to let it write to ~/.cargo/config.toml"),
            )]),
        ),
        labelled(
            "To answer a tool server",
            chat(width).of([news(
                "server",
                "File the parser bugs",
                Signal::Idle,
                Work::NoPr,
                "is waiting for you",
                Some("to answer Linear: Which team should the issues go in?"),
            )]),
        ),
    ])
}

fn waiting_for_you_on_a_phone(_: Combination, _: Width) -> Part {
    waiting_for_you(362)
}

// What the hub tells a chat as one it follows is stopped, `width` wide: by you, or by another chat's agent.
fn stopped(width: u16) -> Part {
    cases().id("stopped").of([
        labelled(
            "Stopped by you",
            chat(width).of([frame(
                "by-you",
                transcript::on_boards::incoming(
                    None,
                    "You stopped",
                    Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
                    None,
                ),
            )]),
        ),
        labelled(
            "Stopped by another chat's agent",
            chat(width).of([frame(
                "by-a-chat",
                transcript::on_boards::incoming(
                    Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr)),
                    "stopped",
                    Some(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr)),
                    None,
                ),
            )]),
        ),
    ])
}

fn stopped_on_a_phone(_: Combination, _: Width) -> Part {
    stopped(362)
}

// A chip among a reply's words, set as the transcript sets one in a paragraph.
fn among(chip: Part) -> Part {
    across().align(Align::Stretch).of([chip])
}

// A line of an agent's reply, of words and chips.
fn reply_line() -> Part {
    across().gap(Space::XSmall).typeset(Type::Body)
}

// An agent's reply, `width` wide, naming a workspace and a chat by their chips, then a proposal by its chip as it waits
// for your answer, once it's answered and once it's withdrawn, as O13 decided, each beside the pull request it's for,
// then a link to a workspace and to an issue that can't be resolved, as O14 and O15 decided.
fn reply_with_links(width: u16) -> Part {
    cases().id("reply").of([
        labelled(
            "A workspace and a chat",
            chat(width).of([
                reply_line().of([
                    words("I started"),
                    among(frame(
                        "workspace",
                        look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, "Move the JSON parser").doing(Signal::Working, Work::NoPr),
                    )),
                    words(","),
                ]),
                reply_line().of([
                    words("and"),
                    among(frame(
                        "chat",
                        look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, "Review the parsers").doing(Signal::Working, Work::NoPr),
                    )),
                    words("reviews it."),
                ]),
            ]),
        ),
        labelled(
            "Waiting for your answer",
            chat(width).of([reply_line().of([
                words("It proposed"),
                among(frame("proposal-waiting", look::proposal_chip(look::ProposalStands::Waiting, "Error types"))),
                words("for"),
                among(frame("for-waiting", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
                words("."),
            ])]),
        ),
        labelled(
            "Answered",
            chat(width).of([reply_line().of([
                words("You answered"),
                among(frame("proposal-answered", look::proposal_chip(look::ProposalStands::Answered, "Error types"))),
                words("for"),
                among(frame("for-answered", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
                words("."),
            ])]),
        ),
        labelled(
            "Withdrawn",
            chat(width).of([reply_line().of([
                words("It withdrew"),
                among(frame("proposal-withdrawn", look::proposal_chip(look::ProposalStands::Withdrawn, "Error types"))),
                words("for"),
                among(frame("for-withdrawn", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
                words("."),
            ])]),
        ),
        labelled(
            "A workspace this hub has no record of",
            chat(width).of([reply_line().of([words("It's in"), among(frame("nowhere", look::unresolved_chip(ChipSize::Small, "Move the TOML parser"))), words(".")])]),
        ),
        labelled(
            "An issue the hub can't see",
            chat(width).of([reply_line().of([words("That's the bug in"), among(frame("unseen", look::unresolved_chip(ChipSize::Small, "#123"))), words(".")])]),
        ),
    ])
}

fn reply_with_links_on_a_phone(_: Combination, _: Width) -> Part {
    reply_with_links(362)
}

// Each drawing for a phone, in the column the transcript has there.
fn calls_on_a_phone(_: Combination, _: Width) -> Part {
    calls(362)
}

fn changes_on_a_phone(_: Combination, _: Width) -> Part {
    changes(362)
}

fn what_the_hub_tells_on_a_phone(_: Combination, _: Width) -> Part {
    what_the_hub_tells(362)
}

fn answering_on_a_phone(_: Combination, _: Width) -> Part {
    reuse("answering", answering_a_question(362))
}

fn answering_a_proposal_on_a_phone(_: Combination, _: Width) -> Part {
    answering_a_proposal(362)
}

fn prompts_on_a_phone(_: Combination, _: Width) -> Part {
    prompts_with_who_inside_outlined(362)
}

fn answered_on_a_phone(_: Combination, _: Width) -> Part {
    answered_by_words(362)
}

pub fn agents_working_together() -> Board {
    board("Agents working together").status(Status::Ready).of([
        says("What an agent starts and sends, as the app would show them, at a desk and on a phone. A workspace or chat an agent started shows in the sidebar and a chat's tabs as any other does, as O1 decided, so it isn't drawn. O1 to O15 are the decisions #556 records. Following pull requests, as O10 and O11 decided, is on its own board."),
        grid(2).of([
            section("Giving direction").id("giving").of([
                says("A chat whose agent starts, prompts, follows, answers and stops other chats and workspaces. Any chat can give direction and receive it."),
                stack().of([
                    explained(
                        "Each call is a line",
                        "Its icon says what it acts on: a window for a workspace, two speech bubbles for a chat and a bell for following, which the app doesn't use yet. The chip has the sidebar's mark, so a failure turns its centre red and a workspace's takes its pull request's colour. Working moves, so here it looks like waiting. As O2, O4 and O9 decided.",
                    )
                    .of([and_on_a_phone(calls(776), phone(calls_on_a_phone))]),
                    explained(
                        "Changing a workspace or chat",
                        "The chip shows the current title. Changing only the title says Renamed. Changing any settings says Changed and shows just the settings requested, in the order model, effort, mode.",
                    )
                    .id("controls")
                    .of([and_on_a_phone(changes(776), phone(changes_on_a_phone))]),
                    explained(
                        "On a phone, a line keeps to its column",
                        "The name opens the chat or workspace. It shortens to fit and what follows it goes on the rows below.",
                    ),
                    explained(
                        "The hub tells it how a chat it follows goes",
                        "Each update starts with the chat’s chip and has a line in the margin. A turn can end with work still running. Open the chat from its chip to read the reply.",
                    )
                    .of([and_on_a_phone(what_the_hub_tells(776), phone(what_the_hub_tells_on_a_phone))]),
                    explained("It answers a question with a call", "The question arrives as an update. The answer is a call.").of([and_on_a_phone(reuse("answering", answering_a_question(776)), phone(answering_on_a_phone))]),
                    explained(
                        "It replies to a proposal",
                        "Answered includes choices and written answers. Replied means the agent sent just a note. The proposal title opens the answers with their questions and the note separately.",
                    )
                    .of([and_on_a_phone(answering_a_proposal(776), phone(answering_a_proposal_on_a_phone))]),
                ]),
            ]),
            section("Following").id("following").of([stack().of([
                explained(
                    "A chat it follows, on its line",
                    "The line stays across turns. Stop ends the follow and leaves the other chat running. Closing either chat or archiving its workspace also ends the follow.",
                )
                .of([and_on_a_phone(followed_chat(776), phone(followed_chat_on_a_phone))]),
                explained(
                    "A chat it follows, waiting for you",
                    "The chat’s name opens that chat. The rest of the line says what it needs you to approve.",
                )
                .of([and_on_a_phone(waiting_for_you(776), phone(waiting_for_you_on_a_phone))]),
                explained(
                    "A chat it follows, stopped",
                    "The update names who stopped the turn and the chat whose turn stopped. Each chat name opens that chat.",
                )
                .of([and_on_a_phone(stopped(776), phone(stopped_on_a_phone))]),
            ])]),
            section("Receiving direction").id("receiving").of([
                says("A chat whose prompts, or answers to its questions, come from another chat's agent."),
                stack().of([
                    explained(
                        "A prompt from another chat says who sent it",
                        "In an outlined bubble, with the sending chat's chip on its first line: its brief, and a later prompt, among the agent's replies and one you sent. As O3 decided.",
                    )
                    .of([and_on_a_phone(prompts_with_who_inside_outlined(776), phone(prompts_on_a_phone))]),
                    explained(
                        "An answer from another chat says who gave it",
                        "A question names the answering chat after the answer. A reply to a proposal starts with the answering chat. The two chips open the chat and the proposal separately.",
                    )
                    .of([and_on_a_phone(answered_by_words(776), phone(answered_on_a_phone))]),
                ]),
            ]),
            stack().of([
                section("In a reply").id("links").of([stack().of([explained(
                    "A link is a small chip among the words",
                    "A workspace's and a chat's carry the sidebar's mark, as O4 decided. A proposal's icon is blue while it waits for you and grey once answered, and once withdrawn it's faint and struck through, as O13 decided. The blue is a draft, since no colour is a proposal's yet. Anything drawn as a chip that can't be resolved, such as a link to nothing on this hub or an issue the hub can't see, has a broken chain in red for its mark and its words muted, as O14 and O15 decided. Pointing at it says why, and a click opens a GitHub one in the browser and nothing else. #3674 builds it.",
                )
                .of([and_on_a_phone(reply_with_links(776), phone(reply_with_links_on_a_phone))])])]),
                section("In the queue").id("queue").of([stack().of([
                    explained(
                        "An agent's prompt steers or queues, as yours does",
                        "An agent sending a chat a prompt steers it or queues it, as you do with Enter or Cmd-Enter.",
                    ),
                    explained(
                        "What the hub tells a chat is queued, then sent at once",
                        "So a restart of the hub doesn't lose it, and it steers the agent at its next chance. It waits while the queue is held or an approval is open. It shows as its line there, and another chat's prompt with From and its chip. You and other agents can edit prompts either of you wrote. You can also remove a prompt or send it now, even one the hub wrote.",
                    )
                    .of([screen("queued-follow-news").cut(0, 0, 928, 104)]),
                ])]),
            ]),
        ]),
    ])
}
