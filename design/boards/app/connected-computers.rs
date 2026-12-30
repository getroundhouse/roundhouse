// The workspace stays on Mac Studio while a chat runs commands on two other Macs.
use board::prelude::*;
use client_transcript::on_boards::{CommandReview, Computer, ComputerStep, Placement, RequestView};
use client_ui::on_boards::ComputerAccess;

fn settings(id: &'static str, source: &'static str, state: ComputerAccess) -> Part {
    stack().id(id).width(1320).height(860).fill(Color::pane()).of([
        stack().width(510).of([reuse(
            id,
            holder("navigation", client_transcript::on_boards::excerpt(860)).of([scene(source).window().cut(0, 0, 510, 860)]),
        )]),
        stack().at(510, 0).width(810).of([reuse(id, frame("page", client_ui::on_boards::computer_access(state)))]),
    ])
}

fn setup() -> Part {
    section("Choose which hubs can ask").id("setup").of([
        says("On MacBook Pro, open App settings → Computer access and turn on Mac Studio. Agents in any workspace on that hub can then ask to run commands here. Only someone on MacBook Pro can enable requests. Anyone connected to Mac Studio can answer in chat."),
        settings("enabled", "access-on-studio", ComputerAccess::Studio),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Before connecting another hub").of([settings("empty", "access-local", ComputerAccess::NoHubs)]),
            part("Requests start off for each hub").of([settings("disabled", "access-on-studio", ComputerAccess::Off)]),
        ]),
        says("Switching hubs leaves these choices alone. Turning off a hub ends access to this computer for all its chats. Turning it back on lets agents ask again."),
    ])
}

fn composer() -> Part {
    scene("working-background").window().cut(569, 678, 928, 182)
}

fn start() -> Part {
    stack().width(944).pad_x(Space::XLarge).pad_y(Space::Small).gap(Space::Large).of([
        frame("prompt", client_transcript::on_boards::yours("Compare Xcode here and on Mac mini with the version in the workspace.")),
        frame(
            "workspace",
            client_transcript::call_line("workspace", Lucide::Terminal, "Ran in workspace on Mac Studio")
                .pill("xcodebuild -version")
                .set_apart("Xcode 26.2"),
        ),
    ])
}

fn laptop() -> Part {
    frame("laptop", client_transcript::on_boards::computer_step(Computer::MacBook, ComputerStep::Version))
}

fn mini(step: ComputerStep) -> Part {
    frame("mini", client_transcript::on_boards::computer_step(Computer::Mini, step))
}

fn approve(review: CommandReview) -> Part {
    frame("request", client_transcript::on_boards::computer_request(Computer::Mini, RequestView::Remote, review))
}

fn discover() -> Part {
    section("Find a computer by name").id("discovery").of([
        says("Ask which computers are available or name one directly. The agent can list connected desktops that allow requests from its hub."),
        stack()
            .width(944)
            .of([holder("available", client_transcript::on_boards::excerpt(260)).of([scene("chat-on-studio").window().cut(561, 80, 944, 260)])]),
        says("Mac Studio runs this workspace, so commands there work even without the desktop app. If the workspace ran in a sandbox instead, hosting the hub alone wouldn’t give the agent access to Mac Studio."),
    ])
}

fn titles(id: &'static str, view: RequestView) -> Part {
    stack().id(id).width(704).fill(Color::pane()).ink(Color::text()).pad(Space::Large).gap(Space::Large).of([reuse(
        id,
        frame("command", client_transcript::on_boards::computer_request(Computer::MacBook, view, CommandReview::Standard)),
    )])
}

fn destination() -> Part {
    section("The same request on two devices").id("destination").of([
        says("The command runs on MacBook Pro. On that Mac, the title says “this computer”. On another device, it says “a remote computer” and names MacBook Pro. The destination and the chat history stay the same."),
        across().id("both-views").gap(Space::XLarge).align(Align::Start).of([
            part("Reading on MacBook Pro").of([titles("local-titles", RequestView::Local)]),
            part("Reading on Mac Studio").of([titles("remote-titles", RequestView::Remote)]),
        ]),
    ])
}

fn in_context() -> Part {
    section("A prompt from MacBook Pro").id("context").of([
        says("The workspace runs on Mac Studio. “Here” means MacBook Pro, where you sent the prompt. The agent can also ask Mac mini, a different computer connected to the same hub."),
        holder("window", client_transcript::on_boards::approval_window()).of([
            scene("chat-on-studio").window().cut(0, 0, 2208, 860),
            holder("first", client_transcript::on_boards::approval_chat(Placement::InChat, 118)).of([
                reuse("first", start()),
                stack().gap(Space::Large).of([
                    frame("here", client_transcript::on_boards::computer_request(Computer::MacBook, RequestView::Local, CommandReview::Standard)),
                    frame(
                        "next",
                        client_transcript::call_line("next", Lucide::Terminal, "Run on Mac mini")
                            .pill("xcodebuild -version")
                            .note("Next for review"),
                    ),
                ]),
                composer(),
            ]),
        ]),
    ])
}

fn phone(_: Combination, _: Width) -> Part {
    holder("mobile", client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
        scene("phone/chat-working").cut(0, 0, 402, 106),
        reuse("phone", approve(CommandReview::Standard)),
        scene("phone/chat-working").cut(0, 707, 402, 167),
    ])
}

fn two_views() -> Part {
    section("Approve from any device").id("views").of([
        says("After you approve the first command, the next request opens for Mac mini. Answer it on your laptop, phone or any other device connected to Mac Studio. The answer applies everywhere."),
        across().id("side-by-side").gap(Space::XXLarge).align(Align::Start).of([
            part("On MacBook Pro").of([holder("sender", client_transcript::on_boards::approval_chat(Placement::InChat, 118)).of([
                reuse("sender", start()),
                reuse("sender", stack().gap(Space::Large).of([laptop(), approve(CommandReview::Standard)])),
                composer(),
            ])]),
            part("On iPhone").of([each([Combination::PHONE]).down([Width::Compact]).draws(phone)]),
        ]),
    ])
}

fn example(id: &'static str, size: u16, review: CommandReview) -> Part {
    stack().id(id).width(size).fill(Color::pane()).ink(Color::text()).pad(Space::Large).of([reuse(id, approve(review))])
}

fn command_details() -> Part {
    section("Review a command").id("details").of([
        says("Deny refuses the request. Run once approves just this command. Allow all in this chat runs it and lets the agent run any command on Mac mini until you revoke access or close the chat."),
        across().align(Align::Start).gap(Space::XLarge).of([
            part("All three answers").of([example("request-card", 704, CommandReview::Standard)]),
            part("With command details open").of([example("info", 704, CommandReview::Details)]),
        ]),
        says("The info button shows why the agent asked, which hub sent the request and what chat access covers. The buttons stay in the same order."),
    ])
}

fn cards(_: Combination, _: Width) -> Part {
    across().id("mobile-cards").align(Align::Start).gap(Space::XLarge).of([
        part("Review a command").of([example("request-card", 402, CommandReview::Standard)]),
        part("Command details").of([example("more", 402, CommandReview::Details)]),
        part("Longer command on a narrower phone").of([example("long", 375, CommandReview::LongCommand)]),
    ])
}

fn small_cards() -> Part {
    section("Review on a phone").id("narrow").of([
        says("Allow all is the shorter label for Allow all in this chat. The command wraps so you can read it in full."),
        each([Combination::PHONE]).down([Width::Compact]).draws(cards),
    ])
}

fn reply() -> Part {
    text("Mac mini is one release behind. The workspace and MacBook Pro both use Xcode 26.2.").typeset(Type::Body)
}

fn after(id: &'static str, state: ComputerStep) -> Part {
    holder(id, client_transcript::on_boards::approval_chat(Placement::InChat, 118)).of([
        reuse(id, start()),
        reuse(id, stack().gap(Space::Large).of([laptop(), mini(state), reply()])),
        scene("chat-on-studio").window().cut(569, 678, 928, 182),
    ])
}

fn parallel() -> Part {
    holder("parallel", client_transcript::on_boards::approval_chat(Placement::InChat, 118)).of([
        reuse("parallel", start()),
        stack().gap(Space::Large).of([
            reuse("parallel", laptop()),
            reuse("parallel", mini(ComputerStep::Version)),
            reply(),
            frame("follow-up", client_transcript::on_boards::yours("Check the iOS SDK on MacBook Pro and Mac mini too.")),
            frame(
                "sdk-laptop",
                client_transcript::call_line("sdk-laptop", Lucide::Terminal, "Running on MacBook Pro").pill("xcrun --sdk iphoneos --show-sdk-version"),
            ),
            frame(
                "sdk-mini",
                client_transcript::call_line("sdk-mini", Lucide::Terminal, "Running on Mac mini").pill("xcrun --sdk iphoneos --show-sdk-version"),
            ),
            frame("working", client_transcript::on_boards::working("1.2s", None)),
        ]),
        composer(),
    ])
}

fn managing() -> Part {
    section("Access belongs to each computer separately").id("managing").of([
        says("Open any command on Mac mini to see whether this chat can run more commands there. Revoke makes it ask next time. The composer stays clear even when several computers have granted access."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Both Macs working at once").of([parallel()]),
            part("Open the command on Mac mini").of([after("manage", ComputerStep::Allowed)]),
            part("After revoking Mac mini").of([after("revoked", ComputerStep::Revoked)]),
        ]),
    ])
}

fn boundary(label: &'static str, id: &'static str, step: ComputerStep) -> Part {
    part(label).of([reuse(id, stack().id("step").width(720).fill(Color::pane()).ink(Color::text()).pad(Space::XLarge).of([mini(step)]))])
}

fn outcomes() -> Part {
    section("What stays in the chat").id("outcomes").of([
        says("Permission lasts until you close the chat or revoke it. A disconnect leaves that permission in place but expires a pending request. Reconnecting never starts a command."),
        grid(2).id("results").gap(Space::XLarge).of([
            boundary("While it runs", "running", ComputerStep::Running),
            boundary("Denied on Mac mini", "denied", ComputerStep::Denied),
            boundary("Disconnected before approval", "expired", ComputerStep::Expired),
            boundary("Disconnected after starting", "lost", ComputerStep::Interrupted),
        ]),
        part("While a request is out of view").of([
            says("Only an unanswered request gets a reminder. Review takes you to the oldest one. Answering it reveals the next command, with a separate decision for each computer."),
            stack()
                .id("away")
                .width(944)
                .fill(Color::pane())
                .ink(Color::text())
                .pad_x(Space::XLarge)
                .pad_y(Space::Large)
                .of([holder("reminder", look::on_boards::transcript_card()).of([frame(
                    "review",
                    client_transcript::on_boards::waiting_to_review("2 requests waiting", "Run xcodebuild -version on MacBook Pro"),
                )])]),
        ]),
    ])
}

pub fn connected_computers() -> Board {
    board("Computer access").status(Status::Ready).of([
        says("Let agents ask to run commands on a connected computer. Approve from any device on the same hub."),
        setup(),
        discover(),
        destination(),
        in_context(),
        two_views(),
        command_details(),
        small_cards(),
        managing(),
        outcomes(),
    ])
}
