// The chat that called start_workspace, from the call to the moment the new agent takes its prompt.
// The Started row belongs to Agents working together. The queue is a desktop gallery build with a start in it.

use board::prelude::*;
use transcript::on_boards::Background;

fn both(draw: fn(Combination, Width) -> Part) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        each([Combination::COMPUTER]).down([Width::Wide]).draws(draw),
        each([Combination::PHONE]).down([Width::Compact]).draws(draw),
    ])
}

fn pane(width: Width) -> Part {
    match width {
        Width::Compact => chat(362),
        Width::Regular | Width::Wide => chat(776),
    }
}

fn chat(width: u16) -> Part {
    stack().width(width).pad(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text())
}

fn example(label: &str, drawing: Part) -> Part {
    stack().gap(Space::Small).of([text(label).canvas(Canvas::Label).ink(Color::text_muted()), drawing])
}

fn reply(words: &str) -> Part {
    text(words).typeset(Type::Body).ink(Color::text())
}

fn started(before_ready: bool) -> Part {
    frame(
        "started",
        transcript::call_line("started", Lucide::AppWindow, "Started")
            .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "lisbon").doing(Signal::SettingUp, Work::NoPr))
            .summary("Fix the JSON parser so it accepts an empty array. Add a regression test.")
            .action(transcript::open_button("open-workspace").off(before_ready)),
    )
}

fn progress(id: &'static str, name: &'static str, mark: Signal, status: &'static str) -> Part {
    frame(
        id,
        transcript::follow_line(id, status).chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, name).doing(mark, Work::NoPr)),
    )
}

fn sent() -> Part {
    frame(
        "sent",
        transcript::call_line("sent", Lucide::MessagesSquare, "Prompt sent")
            .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Fix JSON parsing").doing(Signal::Working, Work::NoPr))
            .opens(false),
    )
}

fn handoff(_: Combination, width: Width) -> Part {
    stack().id("story").gap(Space::XXLarge).of([
        example(
            "1   The calling chat",
            pane(width).id("calling").of([
                reply("I’ll give the parser fix its own workspace."),
                started(false),
                reply("I’ll check the fixtures while lisbon starts."),
                progress("setup", "lisbon", Signal::SettingUp, "setting up"),
            ]),
        ),
        example(
            "2   The new chat",
            pane(width).id("receiving").of([
                frame(
                    "from",
                    transcript::on_boards::from_a_chat(
                        look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Parser cleanup").doing(Signal::Background, Work::NoPr),
                        "Fix the JSON parser so it accepts an empty array. Add a regression test.",
                    ),
                ),
                reply("I’ll reproduce the failure with an empty array first."),
            ]),
        ),
        example(
            "3   Back in the calling chat",
            pane(width)
                .id("delivered")
                .of([sent(), reply("The parser agent has the prompt. I’ll finish the fixture changes here.")]),
        ),
    ])
}

fn creating(width: Width) -> Part {
    pane(width).of([started(true), progress("creating", "lisbon", Signal::SettingUp, "creating workspace")])
}

fn waiting(_: Combination, width: Width) -> Part {
    stack().id("waiting").gap(Space::XLarge).of([
        example("Creating the workspace", reuse("early", creating(width))),
        example("Running setup", pane(width).of([progress("setting-up", "lisbon", Signal::SettingUp, "setting up")])),
        example(
            "Setup has finished and there’s no chat yet",
            pane(width).of([progress("starting-chat", "lisbon", Signal::Idle, "starting chat")]),
        ),
        example(
            "Waiting for the agent to take the prompt",
            pane(width).of([progress("sending", "lisbon", Signal::Idle, "sending prompt")]),
        ),
        example(
            "A longer title",
            pane(width).of([progress("long", "Fix empty arrays in the JSON parser", Signal::SettingUp, "setting up")]),
        ),
    ])
}

fn several(_: Combination, width: Width) -> Part {
    stack().id("many").gap(Space::XLarge).of([
        example(
            "Four starts and a pull request",
            pane(width).of([frame("group", transcript::on_boards::background(Background::Starts))]),
        ),
        example(
            "The same group opened",
            pane(width).of([frame("open-group", transcript::on_boards::background(Background::StartsOpen))]),
        ),
    ])
}

fn warning(id: &'static str, reason: &'static str) -> Part {
    frame(
        id,
        transcript::call_line(id, Lucide::MessagesSquare, "Prompt sent")
            .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Fix JSON parsing").doing(Signal::Working, Work::NoPr))
            .set_apart(reason)
            .opens(false),
    )
}

fn delivered(_: Combination, width: Width) -> Part {
    pane(width)
        .id("accepted")
        .of([reuse("ok", sent()), warning("setup-failed", "setup failed (exit 1)"), warning("setup-stopped", "setup stopped")])
}

fn dropped(id: &'static str, chat: &'static str, why: &'static str) -> Part {
    frame(
        id,
        transcript::call_line(id, Lucide::MessagesSquare, "Prompt not sent")
            .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, chat).doing(Signal::Idle, Work::NoPr))
            .set_apart(why)
            .opens(false),
    )
}

fn no_prompt(_: Combination, width: Width) -> Part {
    stack().id("missed").gap(Space::XLarge).of([
        example(
            "The chat has a name or still says Untitled",
            pane(width).id("dropped").of([
                dropped("closed", "Fix JSON parsing", "chat closed"),
                dropped("removed", "Untitled", "removed from queue"),
                dropped("refused", "Fix JSON parsing", "agent couldn’t accept it"),
                dropped("archived", "Untitled", "workspace archived"),
                frame(
                    "settings",
                    transcript::call_line("settings", Lucide::MessagesSquare, "Prompt not sent")
                        .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Untitled").doing(Signal::Idle, Work::NoPr))
                        .summary("The requested model is unavailable.")
                        .opens(false),
                ),
            ]),
        ),
        example(
            "Only the workspace exists",
            pane(width).id("no-chat").of([
                frame(
                    "archived-early",
                    transcript::call_line("archived-early", Lucide::AppWindow, "Prompt not sent")
                        .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "lisbon").doing(Signal::Idle, Work::NoPr))
                        .set_apart("workspace archived")
                        .opens(false),
                ),
                frame(
                    "no-start",
                    transcript::call_line("no-start", Lucide::AppWindow, "Chat not started")
                        .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "lisbon").doing(Signal::Idle, Work::NoPr))
                        .summary("Couldn’t save the chat.")
                        .opens(false),
                ),
            ]),
        ),
    ])
}

fn gone(_: Combination, width: Width) -> Part {
    stack().id("failed").gap(Space::XLarge).of([
        example(
            "The workspace could not be created",
            pane(width).id("not-made").of([
                frame(
                    "plain",
                    transcript::call_line("plain", Lucide::Plug, "Start workspace")
                        .chip(look::chip(ChipKind::Server, ChipSize::Regular, "roundhouse"))
                        .code("Fix the JSON parser so it accepts an empty array. Add a regression test."),
                ),
                frame(
                    "base",
                    transcript::call_line("base", Lucide::AppWindow, "Couldn’t create")
                        .chip(look::on_boards::unresolved_chip(ChipSize::Regular, "lisbon"))
                        .summary("Branch parser-fixes was not found.")
                        .opens(false),
                ),
            ]),
        ),
        example(
            "The hub restarted during creation",
            pane(width).of([frame(
                "restart",
                transcript::call_line("restart", Lucide::AppWindow, "Couldn’t create")
                    .chip(look::on_boards::unresolved_chip(ChipSize::Regular, "lisbon"))
                    .set_apart("hub restarted")
                    .opens(false),
            )]),
        ),
    ])
}

fn stopped(_: Combination, width: Width) -> Part {
    pane(width).id("stopped").of([
        frame(
            "stop",
            transcript::call_line("stop", Lucide::BellOff, "Stopped following")
                .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "lisbon").doing(Signal::SettingUp, Work::NoPr))
                .set_apart("by you")
                .opens(false),
        ),
        reply("Setup is still running in lisbon. I’ll carry on here."),
    ])
}

fn unknown(_: Combination, width: Width) -> Part {
    stack().id("fallback").gap(Space::XLarge).of([
        example("While following", pane(width).of([frame("unknown-kind", transcript::follow_line("unknown-kind", ""))])),
        example(
            "Only the reason is unfamiliar",
            pane(width).of([
                frame(
                    "unknown-drop",
                    transcript::call_line("unknown-drop", Lucide::MessagesSquare, "Prompt not sent")
                        .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "Fix JSON parsing").doing(Signal::Idle, Work::NoPr))
                        .opens(false),
                ),
                frame(
                    "unknown-before-chat",
                    transcript::call_line("unknown-before-chat", Lucide::AppWindow, "Prompt not sent")
                        .chip(look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, "lisbon").doing(Signal::Idle, Work::NoPr))
                        .opens(false),
                ),
            ]),
        ),
        example(
            "When the hub reports an unfamiliar event",
            pane(width).of([frame("unknown-news", transcript::call_line("unknown-news", Lucide::Bell, "The workspace moved.").opens(false))]),
        ),
    ])
}

pub fn following_a_workspace_start() -> Board {
    board("Following a workspace start").status(Status::Ready).of([
        says("When an agent starts a workspace, its chat follows until the new agent gets the prompt, the handoff fails or you stop following."),
        grid(2).of([
            section("From one chat to another").id("handoff").of([
                says("Started and Following link to the workspace. From links back to the chat that sent the prompt. Prompt sent has one chip for the chat that received it. The agent gets both links when both exist."),
                says("Claude identifies the call, so it gets the Started line. Codex and Antigravity show the ordinary tool call. All three get the follow and its news."),
                both(handoff),
            ]),
            section("While the new workspace starts").id("progress").of([
                says("One line changes at the end of the calling chat. On a phone the progress goes below the name. Stop is available from the start."),
                says("The setup mark moves throughout creation and setup. The workspace chips and Open become active once the workspace is ready, even if setup is still running."),
                says("A screen reader names the follow and its progress, as in “Following the start of lisbon, setting up”."),
                both(waiting),
            ]),
            section("Several starts at once").id("several").of([
                says("Once there are more than four items at the end of the chat, the starts group with other follows. Open the group to see each one and stop it separately."),
                both(several),
            ]),
            stack().of([
                section("The agent has the prompt").id("arrived").of([
                    says("The follow ends here. The new agent can still be working. If setup failed or stopped, the same line says so."),
                    both(delivered),
                ]),
                section("You stop following")
                    .id("stop-following")
                    .of([says("Stop ends this follow and tells the calling agent. The workspace keeps starting."), both(stopped)]),
            ]),
            section("The prompt never arrived").id("undelivered").of([
                says("Open the chat to see what happened. A prompt that never reached the queue can leave its chat untitled. If there’s no chat, the chip names the workspace."),
                both(no_prompt),
            ]),
            section("Creation failed").id("gone").of([
                says("Without a workspace, even Claude shows the ordinary tool call. The news keeps the last name with a broken link. Point at it to see why it won’t open."),
                both(gone),
            ]),
            section("In the desktop queue").id("queue").of([
                says("While the calling agent waits for approval, the news waits in its queue. You can send or remove it. The outline uses the same words and the command line prints the name and link."),
                screen("queued-follow-news").built("workspace-start"),
            ]),
            section("A newer hub").id("newer").of([
                says("You can stop a follow this app doesn’t recognise. For unfamiliar news, the bell and the hub’s words take the place of a more specific line."),
                both(unknown),
            ]),
        ]),
    ])
}
