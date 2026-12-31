// Start where the consequence is visible and follow it until the person can carry on.
use board::prelude::*;
use client_ui::on_boards::ArchiveStage;
use look::on_boards::ButtonState;

fn phone_failure(_: Combination) -> Part {
    stack().width(332).align(Align::Start).pad(Space::Large).gap(Space::Small).fill(Color::pane()).of([
        frame("explanation", client_ui::attached::attachment_details("Photo.jpg", "Over 100 MB")),
        frame("photo", client_ui::attached::failed_attachment("photo", "Photo.jpg", "Over 100 MB")),
    ])
}

fn local() -> Part {
    section("Start with the affected work").id("local").of([
        says("Can someone see what happened and what to do next? If the work already shows the outcome, leave it at that. Otherwise add the missing information as close as possible."),
        stack().of([
            explained(
                "One value needs a correction",
                "Suggest a free name, such as Gmail 2. Preserve a typed name and clear the message once it works.",
            )
            .id("value")
            .of([across().align(Align::Center).gap(Space::XXLarge).of([
                stack()
                    .width(536)
                    .pad(Space::Large)
                    .fill(Color::pane())
                    .gap(Space::Small)
                    .of([text("Name").typeset(Type::Body).ink(Color::text()), frame("duplicate", look::on_boards::name_taken("Gmail"))]),
                says("Keep a short reason in the field. Soften the edge where text scrolls out of view. Put longer guidance below.").width(398),
            ])]),
            explained(
                "One file failed to attach",
                "Show “Failed” after the filename. Keep the reason beside it on desktop. On a phone, tap the chip to see why.",
            )
            .id("files")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                stack().width(536).of([
                    across().pad(Space::Large).gap(Space::Small).fill(Color::pane()).of([
                        frame("attached", look::on_boards::removable_file("notes.md")),
                        frame("attachment-failure", client_ui::attached::failed_attachment("movie", "sidebar.mov", "Over 100 MB")),
                    ]),
                    says("The × on notes.md removes the file. The × on sidebar.mov only dismisses the error. The rest of the prompt is ready to send."),
                ]),
                each([Combination::PHONE]).draws(phone_failure),
            ])]),
            explained(
                "One step needs attention",
                "Make the entire status a button. Use copper to draw attention to the next step. Keep the normal target size.",
            )
            .id("status")
            .of([across().align(Align::Center).gap(Space::XXLarge).of([
                across().width(536).pad(Space::Large).fill(Color::pane()).gap(Space::XLarge).of([
                    text("Gmail").width(260).typeset(Type::Body).ink(Color::text()),
                    frame("approval", look::on_boards::status_action(ControlSize::Regular, ButtonState::Rest)),
                ]),
                says("Show the destination on hover and focus. Reopen the same request on activation. Keep “Signed in” as plain text.").width(398),
            ])]),
            explained(
                "The request failed",
                "If no field is at fault, keep the explanation with the action. Preserve the draft so the person can finish the task.",
            )
            .id("request")
            .of([across().align(Align::Center).gap(Space::XXLarge).of([
                stack().width(536).pad(Space::Large).fill(Color::pane()).gap(Space::Medium).of([
                    across().gap(Space::Small).of([
                        icon(Lucide::TriangleAlert).size(IconSize::Regular).ink(Color::warning()),
                        text("Roundhouse couldn’t reach the service.").typeset(Type::Body).ink(Color::text()),
                    ]),
                    across().justify(Justify::End).gap(Space::Small).of([
                        frame("back", look::button("back", ButtonKind::Quiet, ControlSize::Regular, "Back")),
                        frame("again", look::button("again", ButtonKind::Main, ControlSize::Regular, "Try again")),
                    ]),
                ]),
                says("The check failed before approval. After the browser opens, keep any failure in the server row.").width(398),
            ])]),
        ]),
    ])
}

fn away() -> Part {
    section("When attention has moved").id("away").of([
        says("Someone starts archiving alder and returns to aspen. The archive fails. A timed toast explains why without interrupting the draft. The warning on alder keeps the details within reach. If the person is already reading the explanation at alder, skip the toast."),
        stack().id("away-window").of([
            scene("notice-workspaces").id("chat").window(),
            stack().at(2, 287).width(289).of([frame("warning", client_ui::on_boards::archive_rows(ArchiveStage::Failed))]),
            stack().at(946, 0).width(360).height(846).justify(Justify::End).of([frame("result", look::on_boards::archive_toast())]),
        ]),
    ])
}

fn recovery() -> Part {
    section("What remains after dismissal?").id("recovery").of([
        says("Closing a toast only closes the message. Keep any unfinished work and its recovery with the item. If a search result vanished and there’s nothing left to resolve, the toast can stand alone."),
        across().align(Align::Start).gap(Space::XLarge).of([
            part("1 · In progress").width(313).of([
                frame("busy", client_ui::on_boards::archive_rows(ArchiveStage::Archiving)),
                says("Let the workspace row show progress. There’s no need to announce that the archive started."),
            ]),
            part("2 · Toast closed").width(313).of([
                frame("failed", client_ui::on_boards::archive_rows(ArchiveStage::Failed)),
                says("Open the warning by pointer or keyboard to see the reason without switching chats."),
            ]),
            part("3 · Details open").width(313).of([
                stack().height(172).pad(Space::Large).fill(Color::pane()).of([frame(
                    "details",
                    client_ui::sidebar::archive_details("Folder in use", "Close any apps using alder’s folder, then try again."),
                )]),
                says("Dismiss clears this attempt’s warning. Try again starts a fresh attempt with the usual safeguards."),
            ]),
            part("4 · Archived").width(313).of([
                stack()
                    .height(172)
                    .fill(Color::sidebar())
                    .of([frame("complete", client_ui::on_boards::archive_rows(ArchiveStage::Archived))]),
                says("The workspace leaves the list. Retire its warning and any toast still showing. The changed list is enough confirmation."),
            ]),
        ]),
    ])
}

pub fn notices() -> Board {
    board("Notices").status(Status::Ready).of([
        says("Choose where to explain an outcome by asking what changed, where the person is looking and what still needs their attention."),
        local(),
        away(),
        recovery(),
    ])
}
