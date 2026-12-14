// A chat’s goal above the composer and in the transcript.
use board::prelude::*;
use client_ui::CardLocation;
use client_ui::on_boards::{GoalCard, GoalPlace, GoalView};
use transcript::on_boards::{GoalOutcome, GoalProgress, Placement};

fn heading(id: &str, width: u16, view: GoalView) -> Part {
    stack().width(width).fill(Color::pane()).ink(Color::text()).of([frame(id, client_ui::on_boards::goal_heading(view))])
}

fn example(title: &str, id: &str, width: u16, view: GoalView) -> Part {
    part(title).of([heading(id, width, view)])
}

fn card(id: &str, width: u16, state: GoalCard) -> Part {
    stack().width(width).fill(Color::pane()).ink(Color::text()).of([frame(id, client_ui::on_boards::goal_card(state))])
}

fn placement() -> Part {
    section("In the chat").id("placement").of([
        says("A running goal stays in sight across turns. Its heading sits directly above the composer or above the tray when one is showing. A blocked or completed goal moves into the transcript beside the relevant reply."),
        says("The existing tray keeps its position and controls. A goal can run with no steps and no queued prompts."),
        across()
            .align(Align::Start)
            .gap(Space::XXLarge)
            .of([screen("goal-steps").window().id("desktop"), screen("phone/goal").id("phone")]),
    ])
}

fn start() -> Part {
    section("Set a goal").id("start").of([
        says("Type /goal and a space, then write an outcome Codex can check. Send starts work."),
        says("The goal icon stays satin copper as you type, send and follow the work. “Set goal” and “Goal” share that finish. The hint stays muted."),
        says("For example, “/goal Show PR status at both sidebar widths without covering the branch name.”"),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            example("While you type", "writing", 776, GoalView::Writing),
            example("Sent, waiting for Codex", "starting", 776, GoalView::Starting),
            example("Codex has taken the goal", "active", 776, GoalView::Active),
            example("Codex declined it", "start-failed", 776, GoalView::StartFailed),
        ]),
        says("An empty /goal opens the current goal or waits for an objective. Clear an unfinished goal before starting another."),
        says("Show a goal when the agent can report its state and changes. Offer only the controls the agent supports."),
    ])
}

fn running() -> Part {
    section("While Codex works").id("running").of([
        says("The goal stays above the tray. When both steps and queued prompts are present, the current step comes first and the queue stays next to the composer."),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            part("Goal alone").of([screen("goal-active").id("alone")]),
            part("With queued prompts").of([screen("goal-queued").id("with-queue")]),
            part("With steps").of([screen("goal-checklist").id("with-steps")]),
            part("With both").of([screen("goal-steps").id("with-both")]),
        ]),
        says("Open the goal and steps independently. Queued prompts run when the chat is ready."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Steps open").of([screen("goal-expanded").id("steps-open")]),
            part("Goal open").of([screen("goal-detailsboth").id("goal-open")]),
        ]),
    ])
}

fn opened() -> Part {
    section("Open the goal").id("opened").of([
        says("Usage covers the whole goal. Show a token budget only when Codex reports one. A request can take Codex past it. The amount spent says nothing about how close the goal is to being met."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            example("With a token budget", "details", 776, GoalView::Details),
            example("Without a budget", "no-budget", 776, GoalView::NoBudget),
        ]),
        says("Hide any figure the agent doesn’t report. A goal Codex starts itself appears here too."),
    ])
}

fn waiting() -> Part {
    section("When work stops").id("waiting").of([
        says("Pause lets the current turn finish. Codex won’t start another turn for the goal until you resume. Stop also cancels the turn and holds the queue as usual."),
        says("Both limits use the same satin soft amber goal icon as a blocked goal. The heading names the limit."),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            example("Paused by you", "paused", 680, GoalView::Paused),
            example("The account is out of usage", "limited", 680, GoalView::Limited),
            example("The goal is over budget", "over", 680, GoalView::OverBudget),
            example("Pause failed", "failed", 680, GoalView::PauseFailed),
        ]),
        says("Clearing the goal lets the current turn finish. Pausing, resuming, clearing or meeting a goal leaves the queue alone."),
        example("Checking with the agent after a reconnect", "checking", 680, GoalView::Checking),
    ])
}

fn controls(id: &str, width: u16, place: GoalPlace) -> Part {
    stack()
        .width(width)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame(id, client_ui::on_boards::blocked_controls(place))])
}

fn blocked() -> Part {
    section("When a goal is blocked").id("blocked-goal").of([
        says("Keep Clear goal and Resume goal in reach. The compact row and the full card share the same satin soft amber icon and actions."),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            part("Before the reply").of([controls("before", 896, GoalPlace::Unlinked)]),
            part("Opened above the composer").of([controls("expanded", 896, GoalPlace::Expanded)]),
            part("Below the reply").of([card("blocked", 848, GoalCard::Blocked)]),
            part("After a follow-up").of([controls("blocked-review", 896, GoalPlace::Away(CardLocation::Above))]),
            part("Reading earlier messages").of([controls("below", 554, GoalPlace::Away(CardLocation::Below))]),
        ]),
        says("Until the reply can be located, the chevron opens the card here. Keep it here while open or while a button is pressed."),
        says("Show one card below the reply. Keep the actions at the bottom edge if they would be cut off there. When the card scrolls away, show the compact row above the composer."),
        says("The arrow before Clear goal points to the card. Jump to goal card brings the card and reply into view and leaves the draft alone. Clear goal and Resume goal work in place."),
        says("Show time and tokens for the whole goal on the card. Include a token limit only when Codex reports one."),
    ])
}

fn small(_: Combination, _: Width) -> Part {
    across().gap(Space::XXLarge).align(Align::Start).of([
        example("Start", "write", 390, GoalView::Writing),
        example("Working", "working", 390, GoalView::Active),
        example("Open", "read", 390, GoalView::Details),
        example("Resume", "continue", 390, GoalView::Paused),
    ])
}

fn phone_cards(_: Combination, _: Width) -> Part {
    across().gap(Space::XXLarge).align(Align::Start).of([
        part("Needs help").of([card("blocked", 346, GoalCard::Blocked)]),
        part("Before the reply").of([controls("before", 343, GoalPlace::Unlinked)]),
        part("Opened here").of([controls("expanded", 370, GoalPlace::Expanded)]),
        part("Out of view").of([controls("blocked-review", 370, GoalPlace::Away(CardLocation::Above))]),
        part("Narrow phone").of([controls("below", 343, GoalPlace::Away(CardLocation::Below))]),
        part("Goal met").of([card("met", 346, GoalCard::Met)]),
    ])
}

fn record(id: &str, outcome: GoalOutcome, open: bool, width: u16) -> Part {
    stack()
        .width(width)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame(id, transcript::on_boards::goal_history(outcome, open))])
}

fn examples(outcome: GoalOutcome, width: u16) -> Part {
    stack()
        .gap(Space::XXLarge)
        .of([record("line", outcome, false, width), part("Opened in place").of([record("details", outcome, true, width)])])
}

fn history(width: u16) -> Part {
    across()
        .id("goal-history")
        .pad(Space::XLarge)
        .gap(Space::XXLarge)
        .align(Align::Start)
        .fill(Color::pane())
        .ink(Color::text())
        .of([
            part("After Resume").of([reuse("resume", examples(GoalOutcome::Resumed, width))]),
            part("After Clear").of([reuse("clear", examples(GoalOutcome::Cleared, width))]),
        ])
}

fn outcomes() -> Part {
    section("Back at the original reply").id("outcomes").of([
        says("Once Codex confirms Resume or Clear, leave a searchable line under the reply that explained the block. Remove the controls above the composer. Keep your place in the chat."),
        history(580),
        says("Open the line to read the objective and usage as they were when work stopped. Later work changes only the current totals."),
        says("Show how long the wait lasted only when both times are known. A later message alone tells us nothing about whether someone resumed or cleared a goal."),
        part("When the wait is unknown").of([across()
            .id("untimed")
            .pad(Space::XLarge)
            .gap(Space::XXLarge)
            .align(Align::Start)
            .fill(Color::pane())
            .ink(Color::text())
            .of([
                record("resumed", GoalOutcome::ResumedWithoutTime, false, 580),
                record("cleared", GoalOutcome::ClearedWithoutTime, false, 580),
            ])]),
    ])
}

fn phone(_: Combination, _: Width) -> Part {
    history(346)
}

fn exchange(id: &str, next: GoalProgress) -> Part {
    stack()
        .id(id)
        .width(896)
        .pad(Space::XLarge)
        .fill(Color::pane())
        .ink(Color::text())
        .of([reuse(id, frame("conversation", transcript::on_boards::goal_thread(next)))])
}

fn continuation() -> Part {
    section("After you resume").id("later").of([
        says("The first stop stays with its reply. Only a new block can ask for help. Goal met keeps its own green card with the final totals."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Work stops again").of([exchange("twice", GoalProgress::BlockedAgain)]),
            part("Codex reaches the goal").of([exchange("reached", GoalProgress::Finished)]),
        ]),
    ])
}

fn window() -> Part {
    holder("window", transcript::on_boards::approval_window()).of([
        screen("goal-blocked").window().cut(0, 0, 2208, 860),
        holder("chat", transcript::on_boards::approval_chat(Placement::InChat, 60)).of([
            screen("goal-blocked").window().cut(561, 80, 944, 60),
            stack()
                .width(896)
                .pad_x(Space::Large)
                .of([frame("exchange", transcript::on_boards::goal_thread(GoalProgress::Finished))]),
            screen("goal-blocked").window().cut(569, 678, 928, 182),
        ]),
    ])
}

pub fn goals() -> Board {
    board("Goals in a chat").status(Status::Ready).of([
        says("Set an outcome once and let Codex keep working until it can verify the result or needs you."),
        placement(),
        start(),
        running(),
        opened(),
        waiting(),
        blocked(),
        outcomes(),
        continuation(),
        section("In the workspace").id("workspace").of([window()]),
        section("Goal met").id("finished").of([
            says("Keep the same goal icon. When Codex verifies the outcome, use satin green with the same highlight as the copper in Set goal."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Below the final reply").of([
                    card("met-card", 848, GoalCard::Met),
                    says("Revisit satin in the colour foundations. Compare the same icon in copper, soft amber and green at both sizes to decide when a highlight helps."),
                ]),
                part("In the transcript").of([screen("goal-met").id("met")]),
            ]),
            says("Keep the objective and final usage in the transcript. The next /goal starts fresh without asking the person to clear the last one."),
        ]),
        section("On the phone").id("handheld").of([
            says("The goal travels with the chat. Tap the line for its details, or the pause or play button to act directly."),
            each([Combination::PHONE]).down([Width::Compact]).draws(small),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone_cards),
            says("Tap the line to read the details. The original card has actions only while the goal needs help."),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone),
        ]),
    ])
}
