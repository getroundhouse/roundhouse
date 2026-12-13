// A chat’s goal above the composer.
use board::prelude::*;
use client_ui::on_boards::GoalView;

fn heading(id: &str, width: u16, view: GoalView) -> Part {
    stack().width(width).fill(Color::pane()).ink(Color::text()).of([frame(id, client_ui::on_boards::goal_heading(view))])
}

fn example(title: &str, id: &str, width: u16, view: GoalView) -> Part {
    part(title).of([heading(id, width, view)])
}

fn placement() -> Part {
    section("In the chat").id("placement").of([
        says("The goal stays in sight across turns. Its heading sits directly above the composer or above the tray when one is showing."),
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
        says("For example, “/goal Show PR status at both sidebar widths without covering the branch name.”"),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            example("While you type", "writing", 776, GoalView::Writing),
            example("Set budget, if you want a limit", "budget", 776, GoalView::Budget),
            example("Budget applied to this draft", "budget-set", 776, GoalView::BudgetSet),
            example("Sent, waiting for Codex", "starting", 776, GoalView::Starting),
            example("Codex has taken the goal", "active", 776, GoalView::Active),
            example("Codex declined it", "start-failed", 776, GoalView::StartFailed),
        ]),
        says("Cancel in the budget field keeps the draft. An empty /goal opens the current goal or waits for an objective. Clear the current goal before starting another."),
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
        says("Usage covers the whole goal. A request can take Codex past the budget. The amount spent says nothing about how close the goal is to being met."),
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
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            example("Paused by you", "paused", 680, GoalView::Paused),
            example("Codex needs help", "blocked", 680, GoalView::Blocked),
            example("The account is out of usage", "limited", 680, GoalView::Limited),
            example("The goal is over budget", "over", 680, GoalView::OverBudget),
            example("Set a higher total, then resume", "raise", 680, GoalView::RaiseBudget),
            example("Pause failed", "failed", 680, GoalView::PauseFailed),
        ]),
        says("Clearing the goal lets the current turn finish. Pausing, resuming, clearing or meeting a goal leaves the queue alone."),
        example("Checking with the agent after a reconnect", "checking", 680, GoalView::Checking),
    ])
}

fn small(_: Combination, _: Width) -> Part {
    across().gap(Space::XXLarge).align(Align::Start).of([
        example("Start", "write", 390, GoalView::Writing),
        example("Working", "working", 390, GoalView::Active),
        example("Open", "read", 390, GoalView::Details),
        example("Raise budget", "edit", 390, GoalView::RaiseBudget),
        example("Resume", "continue", 390, GoalView::Paused),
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
        section("Goal met").id("finished").of([
            says("When Codex reports success, show the result and final usage. Dismiss hides the summary."),
            example("Final time and tokens", "met", 776, GoalView::Met),
        ]),
        section("On the phone").id("handheld").of([
            says("The goal travels with the chat. Tap the line for its details, or the pause or play button to act directly."),
            each([Combination::PHONE]).down([Width::Compact]).draws(small),
        ]),
    ])
}
