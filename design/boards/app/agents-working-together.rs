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
                    .summary("Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else.")
                    .action(transcript::open_button("open-workspace")),
            )]),
        ),
        labelled(
            "Starting a chat in this workspace",
            chat(width).of([frame(
                "start-chat",
                transcript::call_line("start-chat", Lucide::MessagesSquare, "Started")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr))
                    .summary("Codex · Review what changed in the four parsers, and send what you find to their chats.")
                    .action(transcript::open_button("open-chat")),
            )]),
        ),
        labelled(
            "Sending a chat a prompt",
            chat(width).of([frame(
                "message",
                transcript::call_line("message", Lucide::MessagesSquare, "Message")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the TOML parser").doing(Signal::Failed, Work::NoPr))
                    .summary("Keep the old error's name as an alias until the CLI moves too.")
                    .action(transcript::open_button("open-message")),
            )]),
        ),
        labelled(
            "Following a chat for one of its turns",
            chat(width).of([frame(
                "follow-turn",
                transcript::call_line("follow-turn", Lucide::Bell, "Following")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::Working, Work::NoPr))
                    .note("until its turn ends")
                    .action(transcript::open_button("open-follow-turn")),
            )]),
        ),
        labelled(
            "Following a chat until it's cancelled",
            chat(width).of([frame(
                "follow-on",
                transcript::call_line("follow-on", Lucide::Bell, "Following")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr))
                    .note("until it's cancelled")
                    .action(transcript::open_button("open-follow-on")),
            )]),
        ),
        labelled(
            "Cancelling it",
            chat(width).of([frame(
                "unfollow",
                transcript::call_line("unfollow", Lucide::BellOff, "Stopped following")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                    .action(transcript::open_button("open-unfollow")),
            )]),
        ),
        labelled(
            "Answering a chat's question",
            chat(width).of([frame(
                "answer",
                transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                    .summary("Chose Split it in two")
                    .action(transcript::open_button("open-answer")),
            )]),
        ),
        labelled(
            "Stopping a chat's turn",
            chat(width).of([frame(
                "stop",
                transcript::call_line("stop", Lucide::MessagesSquare, "Stopped")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                    .action(transcript::open_button("open-stopped")),
            )]),
        ),
        labelled(
            "Closing a chat, which stops its agent",
            chat(width).of([frame(
                "close",
                transcript::call_line("close", Lucide::MessagesSquare, "Closed")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                    .action(transcript::open_button("open-closed")),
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

// What the hub tells a chat giving direction, `width` wide, each as a line built from what the hub records, as O5
// decided.
fn what_the_hub_tells(width: u16) -> Part {
    cases().id("hub-lines").of([
        labelled(
            "As a chat it follows finishes",
            chat(width).of([frame(
                "finished",
                transcript::call_line("finished", Lucide::MessagesSquare, "Finished")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::Idle, Work::Open))
                    .summary("The old name stays as an alias. The tests pass, and the pull request is open.")
                    .action(transcript::open_button("open-finished")),
            )]),
        ),
        labelled(
            "As one asks a question",
            chat(width).of([frame(
                "asked",
                transcript::call_line("asked", Lucide::MessagesSquare, "Asked")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                    .summary("Should the YAML parser's errors stay one type, or split in two?")
                    .action(transcript::open_button("open-asked")),
            )]),
        ),
        labelled(
            "As one makes a proposal",
            chat(width).of([frame(
                "proposed",
                transcript::call_line("proposed", Lucide::MessagesSquare, "Proposed")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                    .summary("Splitting the YAML parser's errors")
                    .action(transcript::open_button("open-proposed")),
            )]),
        ),
        labelled(
            "As one fails",
            chat(width).of([frame(
                "failed",
                transcript::call_line("failed", Lucide::MessagesSquare, "Failed")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the TOML parser").doing(Signal::Failed, Work::NoPr))
                    .summary("The agent exited before its turn ended.")
                    .action(transcript::open_button("open-failed")),
            )]),
        ),
    ])
}

// A chat giving direction, `width` wide, as another chat's question comes, and its agent answers it.
fn answering_a_question(width: u16) -> Part {
    chat(width).id("round-trip").of([
        frame(
            "asked",
            transcript::call_line("asked", Lucide::MessagesSquare, "Asked")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                .summary("Should the YAML parser's errors stay one type, or split in two?")
                .action(transcript::open_button("open-asked")),
        ),
        reply("Split in two, so a file that can't be read isn't taken for one that can't be parsed."),
        frame(
            "answer",
            transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Working, Work::NoPr))
                .summary("Split in two")
                .action(transcript::open_button("open-answer")),
        ),
    ])
}

// A question a chat receiving direction asked and a proposal it made, once the chat giving it has answered them, with Answered by
// and the answering chat's chip after each answer, as O6 decided, `width` wide.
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
            chat(width).of([frame(
                "its-proposal",
                transcript::call_line("its-proposal", Lucide::Split, "Answered")
                    .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Splitting the errors"))
                    .note("Chose A, Split in two")
                    .set_apart("by")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr))
                    .action(transcript::open_button("open-proposal")),
            )]),
        ),
        labelled(
            "A proposal it made, answered with a note",
            chat(width).of([frame(
                "its-proposal-noted",
                transcript::call_line("its-proposal-noted", Lucide::Split, "Answered")
                    .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Splitting the errors"))
                    .note("Chose A, Split in two · with a note")
                    .set_apart("by")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr))
                    .action(transcript::open_button("open-proposal-noted")),
            )]),
        ),
    ])
}

// A chat following #12 until its required checks pass, `width` wide, with the pull request named by its chip on its
// line and in its news, which is titled by what happened, as O10 decided, and the failed check named on its line while
// it stands, as O11 decided.
fn followed_by_chip(width: u16) -> Part {
    cases().of([
        labelled(
            "While it follows",
            chat(width).id("following").of([
                reply("I've opened #12, and I'm following it until its required checks pass."),
                frame(
                    "line",
                    transcript::follow_line("line", "2 required checks running").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
                ),
            ]),
        ),
        labelled(
            "A check fails, and it keeps following",
            chat(width).id("problem").of([
                frame(
                    "failed",
                    transcript::call_line("failed", Lucide::GitPullRequest, "Checks failed")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .summary("lint")
                        .opens(false),
                ),
                reply("The lint check failed on an unused import. I've removed it and pushed again."),
                frame(
                    "line-again",
                    transcript::follow_line("line-again", "2 required checks running").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
                ),
            ]),
        ),
        labelled(
            "A check fails, and it leaves the fix to you",
            chat(width).id("standing").of([
                frame(
                    "left-to-you",
                    transcript::call_line("left-to-you", Lucide::GitPullRequest, "Checks failed")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .summary("lint")
                        .opens(false),
                ),
                reply("The lint check failed on a rule that was turned on today, so I've left it for you to decide."),
                frame(
                    "line-failed",
                    transcript::follow_line("line-failed", "lint failed").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
                ),
            ]),
        ),
        labelled(
            "Its required checks pass, which is what it followed until",
            chat(width).id("until").of([
                frame(
                    "passed",
                    transcript::call_line("passed", Lucide::GitPullRequest, "Checks passed")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .opens(false),
                ),
                reply("#12's required checks passed, so I've added it to the merge queue."),
            ]),
        ),
        labelled(
            "You stop it",
            chat(width).id("you-stop").of([
                frame(
                    "stopped",
                    transcript::call_line("stopped", Lucide::BellOff, "Stopped following")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .set_apart("by you")
                        .opens(false),
                ),
                reply("I've stopped following #12, and left it as it is."),
            ]),
        ),
        labelled(
            "A chat it follows, whose line #3677 adds",
            chat(width).id("chat").of([frame(
                "chat-line",
                transcript::follow_line("chat-line", "until its turn ends").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr)),
            )]),
        ),
    ])
}

fn followed_by_chip_on_a_phone(_: Combination, _: Width) -> Part {
    followed_by_chip(362)
}

// What the hub tells a chat as one it follows waits for you, `width` wide, each line titled Waiting for you, with what
// for after the chat's chip, as O12 decided.
fn waiting_for_you(width: u16) -> Part {
    cases().id("waiting").of([
        labelled(
            "For its plan to be approved",
            chat(width).of([frame(
                "plan",
                transcript::call_line("plan", Lucide::MessagesSquare, "Waiting for you")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                    .summary("to approve its plan, Split the YAML parser's errors in two")
                    .action(transcript::open_button("open-plan")),
            )]),
        ),
        labelled(
            "To run a command",
            chat(width).of([frame(
                "command",
                transcript::call_line("command", Lucide::MessagesSquare, "Waiting for you")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Release the parsers").doing(Signal::Idle, Work::Open))
                    .summary("to run cargo publish -p parsers --dry-run")
                    .action(transcript::open_button("open-command")),
            )]),
        ),
        labelled(
            "To reach the network",
            chat(width).of([frame(
                "network",
                transcript::call_line("network", Lucide::MessagesSquare, "Waiting for you")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Update the lockfile").doing(Signal::Idle, Work::NoPr))
                    .summary("to let it reach crates.io")
                    .action(transcript::open_button("open-network")),
            )]),
        ),
        labelled(
            "To reach a file",
            chat(width).of([frame(
                "file",
                transcript::call_line("file", Lucide::MessagesSquare, "Waiting for you")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Update the lockfile").doing(Signal::Idle, Work::NoPr))
                    .summary("to let it write to ~/.cargo/config.toml")
                    .action(transcript::open_button("open-file")),
            )]),
        ),
        labelled(
            "To answer a tool server",
            chat(width).of([frame(
                "server",
                transcript::call_line("server", Lucide::MessagesSquare, "Waiting for you")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "File the parser bugs").doing(Signal::Idle, Work::NoPr))
                    .summary("to answer Linear: Which team should the issues go in?")
                    .action(transcript::open_button("open-server")),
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
                transcript::call_line("by-you", Lucide::MessagesSquare, "Stopped")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                    .set_apart("by you")
                    .action(transcript::open_button("open-by-you")),
            )]),
        ),
        labelled(
            "Stopped by another chat's agent",
            chat(width).of([frame(
                "by-a-chat",
                transcript::call_line("by-a-chat", Lucide::MessagesSquare, "Stopped")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                    .set_apart("by")
                    .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr))
                    .action(transcript::open_button("open-by-a-chat")),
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
                among(frame("proposal-waiting", look::on_boards::proposal_chip(look::on_boards::ProposalStands::Waiting, "Error types"))),
                words("for"),
                among(frame("for-waiting", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
                words("."),
            ])]),
        ),
        labelled(
            "Answered",
            chat(width).of([reply_line().of([
                words("You answered"),
                among(frame("proposal-answered", look::on_boards::proposal_chip(look::on_boards::ProposalStands::Answered, "Error types"))),
                words("for"),
                among(frame("for-answered", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
                words("."),
            ])]),
        ),
        labelled(
            "Withdrawn",
            chat(width).of([reply_line().of([
                words("It withdrew"),
                among(frame("proposal-withdrawn", look::on_boards::proposal_chip(look::on_boards::ProposalStands::Withdrawn, "Error types"))),
                words("for"),
                among(frame("for-withdrawn", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
                words("."),
            ])]),
        ),
        labelled(
            "A workspace this hub has no record of",
            chat(width).of([reply_line().of([
                words("It's in"),
                among(frame("nowhere", look::on_boards::unresolved_chip(ChipSize::Small, "Move the TOML parser"))),
                words("."),
            ])]),
        ),
        labelled(
            "An issue the hub can't see",
            chat(width).of([reply_line().of([
                words("That's the bug in"),
                among(frame("unseen", look::on_boards::unresolved_chip(ChipSize::Small, "#123"))),
                words("."),
            ])]),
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

fn what_the_hub_tells_on_a_phone(_: Combination, _: Width) -> Part {
    what_the_hub_tells(362)
}

fn answering_on_a_phone(_: Combination, _: Width) -> Part {
    reuse("answering", answering_a_question(362))
}

fn prompts_on_a_phone(_: Combination, _: Width) -> Part {
    prompts_with_who_inside_outlined(362)
}

fn answered_on_a_phone(_: Combination, _: Width) -> Part {
    answered_by_words(362)
}

pub fn agents_working_together() -> Board {
    board("Agents working together").status(Status::Ready).of([
        says("What an agent starts and sends, as the app would show them, at a desk and on a phone. A workspace or chat an agent started shows in the sidebar and a chat's tabs as any other does, as O1 decided, so it isn't drawn. O1 to O15 are the decisions #556 records."),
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
                        "On a phone, a line keeps to its column",
                        "Its Open is only its arrow and its chip gives way, as O7 decided, and what follows what it names goes on the rows under it, as O8 decided.",
                    ),
                    explained(
                        "The hub tells it how a chat it follows goes",
                        "Each as a line saying what happened, with the chat's chip, and a proposal is told as a question is. It leaves out the chat's last reply, which could fill the agent's context. Only a chat that follows the other hears, as O5 and O9 decided.",
                    )
                    .of([and_on_a_phone(what_the_hub_tells(776), phone(what_the_hub_tells_on_a_phone))]),
                    explained(
                        "It answers a question with a call",
                        "The hub tells of the question, and the answer is a call, as O2, O4 and O5 decided.",
                    )
                    .of([and_on_a_phone(reuse("answering", answering_a_question(776)), phone(answering_on_a_phone))]),
                ]),
            ]),
            section("Following").id("following").of([stack().of([
                explained(
                    "A pull request's chip, on its line and in its news",
                    "While it follows, a line at the chat's end says where it stands, naming a check that failed while it stands. Its news is titled by what happened. As O10 and O11 decided. Following a chat has the same line, which #3677 adds.",
                )
                .of([and_on_a_phone(reuse("pull-request", followed_by_chip(776)), reuse("pull-request", phone(followed_by_chip_on_a_phone)))]),
                explained(
                    "A chat it follows, waiting for you",
                    "The chat's chip, then what for, in the plan card's words: approving its plan, which only you can do for now, as #3670 says, or letting it run a command, reach the network or a file, or answer a tool server. Each opens the chat. As O12 decided, and #3677 adds it.",
                )
                .of([and_on_a_phone(waiting_for_you(776), phone(waiting_for_you_on_a_phone))]),
                explained(
                    "A chat it follows, stopped",
                    "Then who stopped it, after a dot: you, or the chat whose agent did. The agent is told which, since you stepping in means something else. A turn that finished or failed has O5's line. As in O6's lines, and #3677 adds it.",
                )
                .of([and_on_a_phone(stopped(776), phone(stopped_on_a_phone))]),
                explained(
                    "Its light while it follows",
                    "A chat with a follow and no turn has the slower light, on the workspace's row in the sidebar and on the chat's tab, both ringed.",
                )
                .of([screen("following-pull-request").window().ring(8, 293, 272, 35).ring(296, 42, 198, 36)]),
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
                        "A question it asked or a proposal it made ends with who answered, after a dot, as O6 decided.",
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
                        "So a restart of the hub doesn't lose it, and it steers the agent at its next chance. It waits there only while the queue is held, as after you stop the chat. It shows as its line there, and another chat's prompt with From and its chip. You can remove either or send it now, but only yours can be changed.",
                    )
                    .of([screen("queued-follow-news").cut(0, 0, 928, 104)]),
                ])]),
            ]),
        ]),
    ])
}
