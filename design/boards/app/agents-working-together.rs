// Agents working together: what an agent starts and sends, as the app would show it, in a chat giving direction and in
// one receiving it, in one following, in a reply, in the queue and on a phone, as the guide's page of that name
// describes it. What's decided and not yet in the app is built as the app would draw it, in the `on_boards` of `look`
// and `transcript`, until the feature is.

use board::prelude::*;

// What a row of an option's drawing shows.
fn case(words: &str) -> Part {
    text(words).typeset(Type::Detail).ink(Color::text_faint())
}

// A stretch of a chat, `width` wide, as the transcript sets it.
fn chat(width: u16) -> Part {
    stack().width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text())
}

// The calls of a chat giving direction, `width` wide, each chip with the mark the sidebar and a chat's tab show, as O2 and O4
// decided.
fn calls(width: u16) -> Part {
    chat(width).id("call-lines").of([
        case("Starting a workspace"),
        frame(
            "start-workspace",
            transcript::call_line("start-workspace", Lucide::AppWindow, "Started")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::SettingUp, Work::NoPr))
                .summary("Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else.")
                .action(transcript::open_button("open-workspace")),
        ),
        case("Starting a chat in this workspace"),
        frame(
            "start-chat",
            transcript::call_line("start-chat", Lucide::MessagesSquare, "Started")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr))
                .summary("Codex · Review what changed in the four parsers, and send what you find to their chats.")
                .action(transcript::open_button("open-chat")),
        ),
        case("Sending a chat a prompt"),
        frame(
            "message",
            transcript::call_line("message", Lucide::MessagesSquare, "Message")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the TOML parser").doing(Signal::Failed, Work::NoPr))
                .summary("Keep the old error's name as an alias until the CLI moves too.")
                .action(transcript::open_button("open-message")),
        ),
        case("Following a chat for one of its turns"),
        frame(
            "follow-turn",
            transcript::call_line("follow-turn", Lucide::Bell, "Following")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::Working, Work::NoPr))
                .note("until its turn ends")
                .action(transcript::open_button("open-follow-turn")),
        ),
        case("Following a chat until it's cancelled"),
        frame(
            "follow-on",
            transcript::call_line("follow-on", Lucide::Bell, "Following")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr))
                .note("until it's cancelled")
                .action(transcript::open_button("open-follow-on")),
        ),
        case("Cancelling it"),
        frame(
            "unfollow",
            transcript::call_line("unfollow", Lucide::BellOff, "Stopped following")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                .action(transcript::open_button("open-unfollow")),
        ),
        case("Answering a chat's question"),
        frame(
            "answer",
            transcript::call_line("answer", Lucide::MessagesSquare, "Answered")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                .summary("Chose Split it in two")
                .action(transcript::open_button("open-answer")),
        ),
        case("Stopping a chat's turn"),
        frame(
            "stop",
            transcript::call_line("stop", Lucide::MessagesSquare, "Stopped")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                .action(transcript::open_button("open-stopped")),
        ),
        case("Closing a chat, which stops its agent"),
        frame(
            "close",
            transcript::call_line("close", Lucide::MessagesSquare, "Closed")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                .action(transcript::open_button("open-closed")),
        ),
        case("Archiving a workspace, whose branch and chats are kept"),
        frame(
            "archive",
            transcript::call_line("archive", Lucide::AppWindow, "Archived").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::Idle, Work::Merged)),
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
            transcript::on_boards::outlined_bubble_with_who_inside(
                look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr),
                "Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else. Done means its tests pass and its pull request is open.",
            ),
        ),
        frame(
            "later",
            transcript::on_boards::outlined_bubble_with_who_inside(
                look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr),
                "The CLI moves in a separate workspace, so drop the alias once your tests pass.",
            ),
        ),
    )
}

// What the hub tells a chat giving direction, `width` wide, each as a line built from what the hub records, as O5
// decided.
fn what_the_hub_tells(width: u16) -> Part {
    chat(width).id("hub-lines").of([
        case("As a chat it follows finishes"),
        frame(
            "finished",
            transcript::call_line("finished", Lucide::MessagesSquare, "Finished")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the JSON parser").doing(Signal::Idle, Work::Open))
                .summary("The old name stays as an alias. The tests pass, and the pull request is open.")
                .action(transcript::open_button("open-finished")),
        ),
        case("As one asks a question"),
        frame(
            "asked",
            transcript::call_line("asked", Lucide::MessagesSquare, "Asked")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                .summary("Should the YAML parser's errors stay one type, or split in two?")
                .action(transcript::open_button("open-asked")),
        ),
        case("As one makes a proposal"),
        frame(
            "proposed",
            transcript::call_line("proposed", Lucide::MessagesSquare, "Proposed")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                .summary("Splitting the YAML parser's errors")
                .action(transcript::open_button("open-proposed")),
        ),
        case("As one fails"),
        frame(
            "failed",
            transcript::call_line("failed", Lucide::MessagesSquare, "Failed")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the TOML parser").doing(Signal::Failed, Work::NoPr))
                .summary("The agent exited before its turn ended.")
                .action(transcript::open_button("open-failed")),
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
    chat(width).of([
        case("A question it asked"),
        frame(
            "its-question",
            transcript::call_line("its-question", Lucide::MessageCircleQuestionMark, "Asked")
                .badge(look::badge(BadgeKind::Plain, "Errors"))
                .summary("Split in two")
                .set_apart("answered by")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr)),
        ),
        case("A proposal it made"),
        frame(
            "its-proposal",
            transcript::call_line("its-proposal", Lucide::Split, "Answered")
                .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Splitting the errors"))
                .note("Chose A, Split in two")
                .set_apart("by")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr))
                .action(transcript::open_button("open-proposal")),
        ),
        case("A proposal it made, answered with a note"),
        frame(
            "its-proposal-noted",
            transcript::call_line("its-proposal-noted", Lucide::Split, "Answered")
                .chip(look::chip(ChipKind::Proposal, ChipSize::Regular, "Splitting the errors"))
                .note("Chose A, Split in two · with a note")
                .set_apart("by")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr))
                .action(transcript::open_button("open-proposal-noted")),
        ),
    ])
}

// A chat following #12 until its required checks pass, `width` wide, with the pull request named by its chip on its
// line and in its news, which is titled by what happened, as O10 decided, and the failed check named on its line while
// it stands, as O11 decided.
fn followed_by_chip(width: u16) -> Part {
    stack().gap(Space::Medium).of([
        case("While it follows"),
        chat(width).id("following").of([
            reply("I've opened #12, and I'm following it until its required checks pass."),
            frame(
                "line",
                transcript::follow_line("line", "2 required checks running").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
            ),
        ]),
        case("A check fails, and it keeps following"),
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
        case("A check fails, and it leaves the fix to you"),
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
        case("Its required checks pass, which is what it followed until"),
        chat(width).id("until").of([
            frame(
                "passed",
                transcript::call_line("passed", Lucide::GitPullRequest, "Checks passed")
                    .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                    .opens(false),
            ),
            reply("#12's required checks passed, so I've added it to the merge queue."),
        ]),
        case("You stop it"),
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
        case("A chat it follows, whose line #3677 adds"),
        chat(width).id("chat").of([frame(
            "chat-line",
            transcript::follow_line("chat-line", "until its turn ends").chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Working, Work::NoPr)),
        )]),
    ])
}

fn followed_by_chip_on_a_phone(_: Combination, _: Width) -> Part {
    followed_by_chip(362)
}

// What the hub tells a chat as one it follows waits for you, `width` wide, each line titled Waiting for you, with what
// for after the chat's chip, as O12 decided.
fn waiting_for_you(width: u16) -> Part {
    chat(width).id("waiting").of([
        case("For its plan to be approved"),
        frame(
            "plan",
            transcript::call_line("plan", Lucide::MessagesSquare, "Waiting for you")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the YAML parser").doing(Signal::Idle, Work::NoPr))
                .summary("to approve its plan, Split the YAML parser's errors in two")
                .action(transcript::open_button("open-plan")),
        ),
        case("To run a command"),
        frame(
            "command",
            transcript::call_line("command", Lucide::MessagesSquare, "Waiting for you")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Release the parsers").doing(Signal::Idle, Work::Open))
                .summary("to run cargo publish -p parsers --dry-run")
                .action(transcript::open_button("open-command")),
        ),
        case("To reach the network"),
        frame(
            "network",
            transcript::call_line("network", Lucide::MessagesSquare, "Waiting for you")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Update the lockfile").doing(Signal::Idle, Work::NoPr))
                .summary("to let it reach crates.io")
                .action(transcript::open_button("open-network")),
        ),
        case("To reach a file"),
        frame(
            "file",
            transcript::call_line("file", Lucide::MessagesSquare, "Waiting for you")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Update the lockfile").doing(Signal::Idle, Work::NoPr))
                .summary("to let it write to ~/.cargo/config.toml")
                .action(transcript::open_button("open-file")),
        ),
        case("To answer a tool server"),
        frame(
            "server",
            transcript::call_line("server", Lucide::MessagesSquare, "Waiting for you")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "File the parser bugs").doing(Signal::Idle, Work::NoPr))
                .summary("to answer Linear: Which team should the issues go in?")
                .action(transcript::open_button("open-server")),
        ),
    ])
}

fn waiting_for_you_on_a_phone(_: Combination, _: Width) -> Part {
    waiting_for_you(362)
}

// What the hub tells a chat as one it follows is stopped, `width` wide: by you, or by another chat's agent.
fn stopped(width: u16) -> Part {
    chat(width).id("stopped").of([
        case("Stopped by you"),
        frame(
            "by-you",
            transcript::call_line("by-you", Lucide::MessagesSquare, "Stopped")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                .set_apart("by you")
                .action(transcript::open_button("open-by-you")),
        ),
        case("Stopped by another chat's agent"),
        frame(
            "by-a-chat",
            transcript::call_line("by-a-chat", Lucide::MessagesSquare, "Stopped")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Review the parsers").doing(Signal::Idle, Work::NoPr))
                .set_apart("by")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::NoPr))
                .action(transcript::open_button("open-by-a-chat")),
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
// for your answer, once it's answered and once it's withdrawn, as O13 decided, each beside the pull request it's for.
fn reply_with_links(width: u16) -> Part {
    chat(width).id("reply").of([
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
        case("Waiting for your answer"),
        reply_line().of([
            words("It proposed"),
            among(frame("proposal-waiting", look::on_boards::proposal_chip(look::on_boards::ProposalStands::Waiting, "Error types"))),
            words("for"),
            among(frame("for-waiting", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
            words("."),
        ]),
        case("Answered"),
        reply_line().of([
            words("You answered"),
            among(frame("proposal-answered", look::on_boards::proposal_chip(look::on_boards::ProposalStands::Answered, "Error types"))),
            words("for"),
            among(frame("for-answered", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
            words("."),
        ]),
        case("Withdrawn"),
        reply_line().of([
            words("It withdrew"),
            among(frame("proposal-withdrawn", look::on_boards::proposal_chip(look::on_boards::ProposalStands::Withdrawn, "Error types"))),
            words("for"),
            among(frame("for-withdrawn", look::chip(ChipKind::PullRequest, ChipSize::Small, "#12").state(PullRequestState::Open))),
            words("."),
        ]),
    ])
}

fn reply_with_links_on_a_phone(_: Combination, _: Width) -> Part {
    reply_with_links(362)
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
        says("What an agent starts, and what it sends, as the app would show them. The sidebar and a chat's tabs show a workspace or chat an agent started as they show any other, as O1 decided, so they aren't drawn. O1 to O13 are the decisions #556 records."),
        section("Giving direction").id("giving").of([
            says("A chat whose agent starts workspaces and chats, sends them prompts, answers their questions and stops them, and hears from the hub how the ones it follows go, drawn by the transcript's and look's code. Any chat can give direction and receive it."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Its calls").of([
                    says("Each call as O2 and O4 decided, and following as O9 decided. The line's icon, a window for a workspace, two speech bubbles for a chat and a bell for following, is one the app doesn't use yet. Working is the mark moving, so in a still picture it looks like waiting, a failure turns its centre red, and a workspace's mark takes its pull request's colour."),
                    calls(776),
                ]),
                part("What the hub tells it").of([
                    says("Each of the hub's prompts as O5 decided, which come only to a chat that follows the other, as O9 decided. A proposal is told as a question is, with Proposed, as the proposing chat's line says. The hub's prompt says what happened and links the chat, as O5 decided. It leaves out the finished chat's last reply, which could fill the agent's context, so the agent reads the chat if it wants more."),
                    what_the_hub_tells(776),
                ]),
                part("Answering another chat's question").of([
                    says("The hub tells of the question, as O5 decided, and the agent's answer is a call, as O2 and O4 decided."),
                    reuse("answering", answering_a_question(776)),
                ]),
            ]),
        ]),
        section("Following").id("following").of([
            says("What a chat that follows a pull request or another chat shows, drawn by the transcript's and look's code. Each is drawn at a desk, then on a phone."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Following a pull request").of([
                    says("From #3684: a chat following #12 until its required checks pass, with the pull request's chip on its line and in its news, which is titled by what happened, as O10 decided. First its line at the chat's end while it follows. Then the news, with the agent's reply after it, as a check fails and the follow goes on, and as one fails and the agent leaves the fix to you, when the line names the failed check, as O11 decided. Then as the required checks pass, which ends it, and as you stop it. The last row is a chat's follow, which #3677 adds."),
                    reuse("pull-request", followed_by_chip(776)),
                    reuse("pull-request", each([Combination::PHONE]).down([Width::Compact]).draws(followed_by_chip_on_a_phone)),
                ]),
                part("A chat it follows, waiting for you").of([
                    says("From #3677: Waiting for you, the chat's chip, then what for, in the plan card's words, as O12 decided. It waits for its plan to be approved, which only you can do for now, as #3670 says, or for your permission to run a command, reach the network or a file, or answer a tool server. Each line opens the chat, as O5's do."),
                    waiting_for_you(776),
                    each([Combination::PHONE]).down([Width::Compact]).draws(waiting_for_you_on_a_phone),
                ]),
                part("A chat it follows, stopped").of([
                    says("From #3677: Stopped, the chat's chip, then who stopped it after a dot, as in O6's lines. That's you, or the chip of the chat whose agent stopped it. The agent is told which, since you stepping in means something other than the work being done. A turn that finished or failed has O5's line."),
                    stopped(776),
                    each([Combination::PHONE]).down([Width::Compact]).draws(stopped_on_a_phone),
                ]),
            ]),
            part("Its light while it follows").of([
                says("From #3684: a chat with a follow and no turn has the slower light, as a chat waiting on a pull request has now. It's on the workspace's row in the sidebar and on the chat's tab, both ringed. This is the gallery's window of a wait, which a follow replaces."),
                screen("waiting-on-pull-request").window().ring(8, 293, 272, 35).ring(296, 42, 198, 36),
            ]),
        ]),
        section("In a reply").id("links").of([
            says("From #3674: an agent's reply names a workspace, a chat and a proposal by their links, each a small chip among its words, drawn by the transcript's and look's code. The workspace's and the chat's carry the sidebar's mark, as O4 decided. A proposal's icon is blue while it waits for your answer, the one that needs you, and grey once answered, as a call's proposal chip is. Once withdrawn it's faint, with its name struck through, as O13 decided. The blue is a draft, as no colour in the palette is a proposal's yet. Drawn at a desk, then on a phone."),
            reply_with_links(776),
            each([Combination::PHONE]).down([Width::Compact]).draws(reply_with_links_on_a_phone),
        ]),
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
        section("On a phone").id("phone").of([
            says("What's decided, drawn by the same code for a phone in a compact layout, in the column the transcript has there, with a line's Open only its arrow and a chip that gives way, as O7 decided, and what follows what a line names on the rows under it, as O8 decided."),
            each([Combination::PHONE]).down([Width::Compact]).draws(on_a_phone),
        ]),
    ])
}
