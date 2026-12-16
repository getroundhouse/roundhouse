// A card takes its surface from where it sits.
use board::prelude::*;

fn update(_: Reach) -> Part {
    stack().width(300).of([frame(
        "update",
        look::on_boards::panel(
            look::card(CardKind::InPlace, CardWidth::Fills)
                .heading(look::card_heading("Update ready"))
                .child(look::on_boards::main_action(
                    look::button("restart", ButtonKind::Main, ControlSize::Regular, "Restart to update").full_width(),
                )),
        ),
    )])
}

fn form(_: Reach) -> Part {
    stack().width(320).of([frame(
        "form",
        look::card(CardKind::Inset, CardWidth::Fills)
            .roomy()
            .heading(look::card_heading("Project name"))
            .child(look::on_boards::name_field("Signals"))
            .child(look::on_boards::main_action(look::button("save", ButtonKind::Main, ControlSize::Regular, "Save").full_width())),
    )])
}

fn over(width: CardWidth, _: Reach) -> Part {
    across().pad(Space::Medium).of([frame(
        "over",
        look::card(CardKind::Over, width)
            .heading(look::card_heading("Workspace").mark(Lucide::Folder))
            .child("Project settings"),
    )])
}

fn chat(_: Reach) -> Part {
    stack().width(300).gap(Space::Large).of([
        frame(
            "summary",
            look::card(CardKind::Chat, CardWidth::Fills)
                .heading(look::card_heading("Summary"))
                .child("The settings now show the project name."),
        ),
        frame("request", transcript::on_boards::entry(transcript::on_boards::Entry::Plan)),
    ])
}

fn existing(_: Reach) -> Part {
    stack().width(300).gap(Space::Large).of([
        frame(
            "account",
            look::card(CardKind::NeedsYou, CardWidth::Fills)
                .heading(look::card_heading("Choose an account"))
                .child("All accounts are at their limit."),
        ),
        frame(
            "failed",
            look::card(CardKind::Stopped, CardWidth::Fills)
                .heading(look::card_heading("Request failed"))
                .child("The connection timed out."),
        ),
    ])
}

pub fn cards() -> Board {
    board("Cards").status(Status::Ready).of([
        says("Use a thin edge to keep a panel apart from what surrounds it. Only a card that overlaps the work casts a shadow."),
        section("On the page").id("panels").of([stack().of([
            explained(
                "A panel stays in place",
                "A warm grey ground separates Update ready from the sidebar. The full-width action carries the stronger colour. Keep its lettering steady through hover and press.",
            )
            .of([each(Reach::ALL).draws(update)]),
            explained(
                "An inset groups a form",
                "Give related fields a shared inset. Room around the heading and answers takes the place of another divider.",
            )
            .of([each(Reach::ALL).draws(form)]),
        ])]),
        section("Over the work").id("overlays").of([stack().of([explained(
            "Size the card to its contents",
            "A short label can set its own width. Choose Small for a few lines and Regular when a full line needs more room. Cards inside a column fill its width.",
        )
        .of([each([CardWidth::Content, CardWidth::Small, CardWidth::Regular]).down(Reach::ALL).draws(over)])])]),
        section("In the conversation").id("chat").of([stack().of([explained(
            "A summary and a request",
            "A summary sits directly on the inset. Give a request a thin edge and a small copper mark. A plan opens in its own tab for review.",
        )
        .of([each(Reach::ALL).draws(chat)])])]),
        section("Status colours in the app today").id("existing").of([stack().of([explained(
            "Current account and failure cards",
            "These fills still appear when a chat needs an account or a request fails. Plans, questions and goals use the neutral transcript design above.",
        )
        .of([each(Reach::ALL).draws(existing)])])]),
    ])
}
