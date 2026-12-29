// How a title check appears among the other events of a chat.
use board::prelude::*;
use client_transcript::on_boards::DiagnosticView;

fn transcript(id: &'static str, view: DiagnosticView, width: u16) -> Part {
    stack()
        .width(width)
        .pad_x(Space::Large)
        .pad_y(Space::XXLarge)
        .of([frame(id, client_transcript::on_boards::diagnostics(view))])
}

fn details(width: Width) -> Part {
    match width {
        Width::Wide | Width::Regular => transcript("details", DiagnosticView::TitleDetails, 704),
        Width::Compact => transcript("details", DiagnosticView::TitleDetails, 368),
    }
}

pub fn title_diagnostics() -> Board {
    board("Automatic titles in chat diagnostics").status(Status::Ready).of([
        says("See whether Roundhouse checked a title even when the words stayed the same."),
        section("From the first prompt").id("first").of([
            says("Both settings start here. Show one result when the same call names the chat and workspace. Show when the hub included a GitHub issue headline."),
            transcript("initial", DiagnosticView::FirstTitle, 704),
            says("Without a matching level 1 model, show the skipped check below. The chat keeps its first line or stays untitled if the prompt has only an image."),
        ]),
        section("When another chat supplies the title").id("supplied").of([
            says("Skip the first model call. Show the title and who supplied it. Only a new workspace shares its first chat’s title. The first completed turn can establish the summary."),
            transcript("starting-chat", DiagnosticView::SuppliedTitle, 704),
        ]),
        section("After a turn").id("after").of([
            says("Show one result in Diagnostics. The chat stays quiet when diagnostics are hidden."),
            says("Put the outcome first so it stays visible in a narrow chat. A check can keep the title and still update the summary."),
            transcript("kept", DiagnosticView::TitleKept, 704),
        ]),
        section("Open the result").id("inspect").of([
            says("Show the model, the turn events and the summary saved by this check. Point to the earlier check that supplied the prior summary."),
            says("Copy details includes the event reference and counts. Leave out titles, summaries, prompts and replies."),
            each([Width::Regular, Width::Compact]).draws(details),
        ]),
        section("A new goal").id("change").of([
            says("A chat title change can schedule a workspace check. Show the result when it arrives, with the number of chats it considered."),
            says("Here two chat titles changed within 15 seconds. Show the workspace result once, in the chat that started the batch."),
            transcript("changed", DiagnosticView::TitlesChanged, 704),
        ]),
        section("Other outcomes").id("problems").of([
            says("Examples from separate turns. Say whether the hub skipped the check, ignored a late answer or could not use the reply."),
            transcript("outcomes", DiagnosticView::TitleProblems, 704),
        ]),
    ])
}
