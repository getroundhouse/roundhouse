// A person reviewing one tool call while they have a draft in the composer.
use board::prelude::*;
use client_ui::on_boards::{ImageChange, Reason};
use transcript::on_boards::{Placement, ToolRequest};

// For the approval-draft build, plan-mode types “Also check what happens when the hub is offline.”
fn draft() -> Part {
    screen("plan-mode").built("approval-draft")
}

// The reviewing build draws the Codex chat running just before it requests the patch, and types
// “Please send me the link when it’s filed.” in plan-mode.
fn window(id: &'static str, base: &'static str, chat: Part) -> Part {
    holder(id, transcript::on_boards::approval_window()).of([screen(base).window().cut(0, 0, 2208, 860), chat])
}

fn chat(
    id: &'static str,
    placement: Placement,
    source: &'static str,
    height: u16,
    review: Part,
    composer: Part,
) -> Part {
    holder(id, transcript::on_boards::approval_chat(placement, height)).of([
        screen(source).window().cut(561, 80, 944, height),
        review,
        composer,
    ])
}

fn review(id: &'static str, request: ToolRequest, source: &'static str, y: u16, height: u16) -> Part {
    holder(id, transcript::on_boards::tool_review(request, height)).of([screen(source).cut(33, y, 862, height)])
}

fn tests(id: &'static str, writing: bool) -> Part {
    chat(
        id,
        Placement::InChat,
        "approval",
        208,
        reuse(id, frame("request", transcript::on_boards::command_review(writing))),
        draft(),
    )
}

fn image_request(id: &'static str, change: ImageChange, reason: Reason) -> Part {
    stack()
        .id(id)
        .width(816)
        .pad(Space::XLarge)
        .fill(Color::pane())
        .ink(Color::text())
        .of([reuse(id, frame("review", client_ui::on_boards::project_image_approval(change, reason)))])
}

fn reasons() -> Part {
    question("Q3", "Where does the agent explain the change?").options(Arrange::Across).of([
        says("You’ve just chosen Review after reading an earlier turn. Can you tell what the agent wants, why, and what approving it does from here?"),
        option("in-request", "In the request").of([
            image_request("repair", ImageChange::Fix, Reason::InReview),
            cost("The reason travels with the request. It adds a heading and can repeat what the agent just said."),
        ]),
        option("before-request", "In the conversation").of([
            image_request("before", ImageChange::Fix, Reason::InChat),
            cost("The explanation reads like any reply. If Review lands on the request, the reason can already be out of view."),
        ]),
        recommend(
            "in-request",
            "Keep the reason with the change so you can judge it without reading back. Say who gave the reason. Only Roundhouse describes what approval does.",
        ),
    ])
}

fn scope() -> Part {
    section("What you’re approving").id("scope").of([
        says("The header identifies the workspace. For a command or edit there, show the command or the files that would change. An image script affects future workspaces, so name the project and provider and say what saving it does."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("A command in one workspace").of([stack()
                .id("single")
                .width(816)
                .pad(Space::XLarge)
                .fill(Color::pane())
                .ink(Color::text())
                .of([frame("run", transcript::on_boards::command_review(false))])]),
            part("A project without an image").of([image_request("first", ImageChange::SetUp, Reason::InReview)]),
        ]),
    ])
}

fn place() -> Part {
    section("Review the call in the conversation").id("placement").of([
        says("You're writing a follow-up when the agent asks to run the desktop tests. The composer keeps your draft and focus. Only the review can approve a call."),
        window("inline-window", "approval", tests("inline-chat", false)),
    ])
}

fn answered(id: &'static str, approved: bool) -> Part {
    chat(
        id,
        Placement::InChat,
        "approval",
        208,
        reuse(id, frame("answer", transcript::on_boards::answered_tool(approved))),
        draft(),
    )
}

fn command() -> Part {
    section("One command, one decision").id("command").of([
        says("With the review focused, 1 selects approval, 2 selects denial and Enter confirms. Where available, 0 opens the field for a written denial. Typing in a draft cannot choose an answer. Each new request needs a fresh choice."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("At the call").of([tests("at-call", false)]),
            part("Deny with feedback").of([tests("feedback", true)]),
            part("Once approved, before the result").of([answered("allowed", true)]),
            part("Once denied, with the instructions").of([answered("denied", false)]),
        ]),
    ])
}

fn other_requests() -> Part {
    section("What the agent wants to do").id("tools").of([
        says("Keep the actual inputs in view. Show the server for a tool call and the paths and changes for edits. Offer written feedback only when the agent accepts it."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("An image script for a project").of([holder("script", transcript::on_boards::approval_chat(Placement::InChat, 112)).of([
                stack().width(944).pad_x(Space::XLarge).pad_y(Space::Small).gap(Space::Large).of([
                    frame("prompt", transcript::on_boards::yours("Find out why the rebuild failed and suggest a fix.")),
                    frame("read", transcript::call_line("read", Lucide::FileText, "Read the build log and image script")),
                ]),
                frame("change", client_ui::on_boards::project_image_approval(ImageChange::Fix, Reason::InReview)),
                screen("working-background").window().cut(569, 678, 928, 182),
            ])]),
            part("One file").of([chat(
                "edit",
                Placement::InChat,
                "approval-edit",
                208,
                review("edit-request", ToolRequest::Edit, "approval-edit", 104, 117),
                screen("working-background").window().cut(569, 678, 928, 182),
            )]),
            part("A patch from Codex").of([chat(
                "patch",
                Placement::InChat,
                "approval-patch",
                100,
                review("patch-request", ToolRequest::Patch, "approval-patch", 104, 161),
                screen("approval-patch").built("reviewing").window().cut(569, 678, 928, 182),
            )]),
            part("A tool on a GitHub server").of([chat(
                "issue",
                Placement::InChat,
                "approval-mcp",
                100,
                review("issue-request", ToolRequest::Issue, "approval-mcp", 81, 152),
                screen("plan-mode").built("reviewing"),
            )]),
        ]),
    ])
}

fn several() -> Part {
    section("Three subagents are waiting").id("several").of([
        says("Only the oldest request offers actions. While you read earlier messages, Review takes you to it. Each answer advances one request. No action approves the queue."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The first request").of([holder("multiple", transcript::on_boards::approval_chat(Placement::InChat, 146)).of([
                screen("approval-denying").window().cut(561, 92, 944, 146),
                review("subagent", ToolRequest::Subagent, "approval-full-access", 81, 160),
                screen("working-background").window().cut(569, 678, 928, 182),
            ])]),
            part("While the call is out of view").of([chat(
                "away",
                Placement::AboveComposer,
                "approval-denied",
                514,
                holder("return", look::on_boards::transcript_card()).of([frame("waiting", transcript::on_boards::waiting_to_review("3 requests waiting", "Run the guide preview"))]),
                screen("working-background").window().cut(569, 678, 928, 182),
            )]),
        ]),
    ])
}

fn today() -> Part {
    section("Where approvals appear today").id("today").of([
        says("The gallery shows tool approvals in the composer’s place. Plan approval already lives in the transcript. The computer use board covers its separate choices for one chat or a project."),
        grid(3).gap(Space::XLarge).of([
            screen("approval").window().id("current"),
            screen("approval-full-access").window(),
            screen("approval-denying").window(),
            screen("approval-edit").window(),
            screen("approval-patch").window(),
            screen("approval-mcp").window(),
            screen("approval-dictation").window(),
            screen("queued-follow-news").window(),
            screen("approval-denied").window(),
            screen("plan-approval").window(),
        ]),
    ])
}

pub fn tool_approvals() -> Board {
    board("Tool approvals").status(Status::Exploring).of([
        says("One decision covers one tool call. A change to project settings can last beyond the call. These examples keep D’s dark frame with 16px at the sides and 12px above and below."),
        decided(
            "2026-12-13",
            "A · The request opens at the tool call so you can read it in context. The composer keeps your draft and focus.",
        )
        .name("Q1 · Where a tool request waits"),
        decided(
            "2026-12-13",
            "Use the same dark fill as the image script for all inline tool approvals. The lighter panel stands out too much in the conversation.",
        )
        .name("The panel colour"),
        decided(
            "2026-12-13",
            "Keep the small indicator above the composer while the request is off screen. Review takes you back to the request with the draft intact.",
        )
        .name("Returning to a waiting request"),
        reasons(),
        scope(),
        place(),
        command(),
        other_requests(),
        several(),
        today(),
    ])
}
