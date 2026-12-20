// A reported change of model, where it happened and on the finished turn.
use board::prelude::*;
use client_transcript::on_boards::Turn;

fn report(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => changes(776),
        Width::Compact => changes(362),
    }
}

fn changes(width: u16) -> Part {
    stack().id("steps").width(width).pad_x(Space::Small).gap(Space::Small).of([
        frame("read", client_transcript::call_line("read", Lucide::FileText, "Read src/sidebar.rs").opens(false)),
        frame("report", client_transcript::on_boards::rerouted()),
        frame("edit", client_transcript::call_line("edit", Lucide::FilePen, "Edit src/sidebar.rs").opens(false)),
    ])
}

fn sample(id: &'static str, turn: Turn) -> Part {
    stack().align(Align::Start).of([frame(id, client_transcript::on_boards::models_in_turn(turn))])
}

pub fn turn_card() -> Board {
    board("Models in a turn").status(Status::Ready).of([
        says("See where Codex reported a reroute and find both models again on the finished turn."),
        section("In the chat").id("chat").of([
            says("The line sits where the report arrived, here between reading a file and editing it."),
            says("Codex reports only the first mismatch in a turn. The time runs from the start of the turn to that report."),
            each([Reach::Desk]).down([Width::Wide]).draws(report),
            each([Reach::Handheld]).down([Width::Compact]).draws(report),
        ]),
        section("On the turn card").id("models").of([
            says("Rest the pointer on the time at the end of the turn to see its card."),
            says("Give each model a labeled row above the times so the names have equal weight and stay in one place."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("One model").of([sample("one", Turn::OneModel)]),
                part("You changed models after a plan").of([sample("plan", Turn::ChangedAfterPlan)]),
            ]),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Rerouted before the first reply").of([sample("before", Turn::BeforeFirstReply)]),
                part("Rerouted after the first reply").of([sample("during", Turn::AfterFirstReply)]),
            ]),
            says("Requested names a model that may never have answered. Rerouted to names the reported model, which may change again."),
        ]),
    ])
}
