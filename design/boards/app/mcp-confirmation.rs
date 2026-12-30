// A tool server asks the person to confirm a call in the chat.
use board::prelude::*;
use client_transcript::on_boards::{Confirmation, Placement, QuestionView, ServerDecision, ServerForm};
use client_ui::CardLocation;

fn request(id: &'static str, example: Confirmation) -> Part {
    frame(id, client_transcript::on_boards::confirmation(example))
}

fn pane(id: &'static str, width: u16, padding: Space) -> Part {
    stack().id(id).width(width).pad(padding).fill(Color::pane()).ink(Color::text())
}

fn sample(id: &'static str, example: Confirmation) -> Part {
    pane(id, 680, Space::XLarge).of([reuse(id, request("card", example))])
}

fn conversation() -> Part {
    holder("chat", client_transcript::on_boards::approval_chat(Placement::InChat, 144)).of([
        stack().width(944).pad(Space::XLarge).of([frame("before", client_transcript::on_boards::draft_message())]),
        request("mail", Confirmation::Mail),
        scene("working-background").window().cut(569, 678, 928, 182),
    ])
}

fn reminder(example: Confirmation, location: CardLocation, count: Option<&'static str>) -> Part {
    holder("reminder", look::on_boards::transcript_card()).of([frame("jump", client_transcript::on_boards::pending_servers(example, location, count))])
}

fn away_on_phone(_: Combination, _: Width) -> Part {
    holder("away", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 600)).of([scene("phone/goal-review").cut(0, 0, 402, 600), reminder(Confirmation::Mail, CardLocation::Below, None), typing()])
}

fn after_review() -> Part {
    holder("returned", client_transcript::on_boards::approval_chat(Placement::InChat, 8)).of([
        stack().width(944).height(8),
        stack().width(896).gap(Space::Small).of([
            request("destination", Confirmation::Mail),
            holder("later", client_transcript::on_boards::excerpt(324)).of([scene("steered").window().cut(585, 80, 896, 324)]),
        ]),
        scene("approval-draft"),
    ])
}

fn review() -> Part {
    section("Return to the request").id("review").of([
        says("As with questions, show Review above the composer when either end of a pending card scrolls out of view. The arrow points toward the request."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("The request is higher in the chat").of([holder("above", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 525)).of([
                scene("steered").window().cut(561, 80, 944, 525),
                reuse("desk", reminder(Confirmation::Mail, CardLocation::Above, None)),
                scene("approval-draft"),
            ])]),
            part("After choosing Review").of([after_review()]),
            part("Reading earlier messages").of([each([Combination::PHONE]).down([Width::Compact]).draws(away_on_phone)]),
        ]),
        says("Review jumps to the top of the card and keeps your draft and any form entries. Hide the shortcut while as much of the card as fits is visible, or once the request ends. Only the card has the buttons to answer."),
    ])
}

fn phone(_: Combination, _: Width) -> Part {
    pane("narrow", 402, Space::Large).of([request("send", Confirmation::Mail)])
}

fn sharing(_: Combination, _: Width) -> Part {
    pane("project", 402, Space::Large).gap(Space::XSmall).of([
        request("access", Confirmation::Sharing),
        frame("audience", client_transcript::on_boards::sharing_answers()),
    ])
}

fn surface(id: &'static str, width: u16, content: Part) -> Part {
    pane(id, width, Space::Large).of([reuse(id, content)])
}

fn form(id: &'static str, example: ServerForm) -> Part {
    surface(id, 596, frame("fields", client_transcript::on_boards::server_form(example)))
}

fn phone_form(id: &'static str, example: ServerForm) -> Part {
    holder(id, client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
        scene("phone/chat-working").cut(0, 0, 402, 106),
        reuse(id, frame("fields", client_transcript::on_boards::server_form(example))),
        typing(),
    ])
}

fn compact_forms(_: Combination, _: Width) -> Part {
    across()
        .id("phone-forms")
        .gap(Space::XXLarge)
        .align(Align::Start)
        .of([phone_form("booking", ServerForm::Invalid), phone_form("choices", ServerForm::Report)])
}

fn forms() -> Part {
    section("Review the fields").id("forms").of([
        says("Each card holds one flat form. Label optional fields. Show the server’s defaults, let the person edit them and send only when they choose Submit."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Choose one or several").of([form("choices", ServerForm::Report)]),
            part("Text and email").of([form("form", ServerForm::Ticket)]),
            part("Date, time and a link").of([form("publish", ServerForm::Publication)]),
        ]),
        says("A numbered list takes one choice. Checkboxes take several. A required yes-or-no field has one checkbox. For an optional field, choose Yes or No, or select the same answer again to clear it. Decline refuses the request. Cancel dismisses it without a decision. Neither shares the entries."),
    ])
}

fn validation() -> Part {
    section("Fix an answer").id("validation").of([
        says("Keep other entries intact. Explain the correction at the field and leave Submit unavailable until required fields, formats and limits are satisfied."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Missing or invalid answers").of([form("invalid", ServerForm::Invalid)]),
            part("Ready to submit").of([form("valid", ServerForm::Booking)]),
            part("On a phone").of([each([Combination::PHONE]).down([Width::Compact]).draws(compact_forms)]),
        ]),
    ])
}

fn past(id: &'static str, decision: ServerDecision, view: QuestionView) -> Part {
    frame(id, client_transcript::on_boards::server_history(decision, view))
}

fn history() -> Part {
    section("After the decision").id("history").of([
        says("Collapse the card where it was asked. Use the server name recorded on the request, even if another server now uses it. Open the line to check what you chose. The tool’s own result tells you whether the action succeeded."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Past requests").of([surface(
                "outcomes",
                616,
                stack().gap(Space::Large).of([
                    past("confirmed", ServerDecision::Confirmed, QuestionView::Closed),
                    past("chosen", ServerDecision::Chosen, QuestionView::Closed),
                    past("declined", ServerDecision::Refused, QuestionView::Closed),
                    past("submitted", ServerDecision::Submitted, QuestionView::Closed),
                    past("canceled", ServerDecision::Cancelled, QuestionView::Closed),
                    past("expired", ServerDecision::Expired, QuestionView::Closed),
                ]),
            )]),
            part("The selected option").of([surface("permission", 660, past("choice", ServerDecision::Chosen, QuestionView::Open))]),
            part("Submitted answers").of([surface("answers", 580, past("reply", ServerDecision::Submitted, QuestionView::Open))]),
            part("An expired request").of([surface("ended", 580, past("expired", ServerDecision::Expired, QuestionView::Open))]),
        ]),
        says("Open a submitted form to see each field and the answer sent to the server. Anyone who can read the chat can see those answers. Keep drafts out of the history when a request is declined, canceled or expires."),
    ])
}

fn next(id: &'static str, example: Confirmation, location: CardLocation, count: &'static str) -> Part {
    reuse(id, reminder(example, location, Some(count)))
}

fn typing() -> Part {
    scene("phone/chat-steering").cut(0, 707, 402, 167)
}

fn navigate(_: Combination, _: Width) -> Part {
    across().id("navigation").gap(Space::XXLarge).align(Align::Start).of([
        part("Three requests above").of([holder("waiting", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 600)).of([
            scene("phone/goal-review").cut(0, 0, 402, 600),
            next("first", Confirmation::Mail, CardLocation::Above, "3 requests"),
            typing(),
        ])]),
        part("Review goes to Mail").of([holder("first-request", client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
            scene("phone/chat-working").cut(0, 0, 402, 106),
            request("send-review", Confirmation::Mail),
            next("second", Confirmation::Files, CardLocation::Below, "2 more requests"),
            typing(),
        ])]),
        part("After submitting").of([holder("second-request", client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
            scene("phone/chat-working").cut(0, 0, 402, 106),
            stack()
                .width(370)
                .gap(Space::Large)
                .of([past("sent", ServerDecision::Chosen, QuestionView::Closed), request("delete-review", Confirmation::Files)]),
            next("third", Confirmation::Simple, CardLocation::Below, "1 more request"),
            typing(),
        ])]),
    ])
}

fn multiple() -> Part {
    section("Several requests waiting").id("several").of([
        says("One Review row counts requests outside the visible chat. Its icon and arrow point to the next one. Start with the oldest, then move in chat order and wrap to the first."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("On a phone").of([each([Combination::PHONE]).down([Width::Compact]).draws(navigate)]),
            part("At the first request on desktop").of([holder("desktop-many", client_transcript::on_boards::approval_chat(Placement::InChat, 144)).of([
                stack().width(944).pad(Space::XLarge).of([frame("draft", client_transcript::on_boards::draft_message())]),
                request("oldest", Confirmation::Mail),
                next("more", Confirmation::Files, CardLocation::Below, "2 more requests"),
                scene("approval-draft"),
            ])]),
        ]),
        says("Review only moves the chat. Answering one request leaves the others pending. Keep what you’ve typed in the composer and each unfinished form."),
    ])
}

pub fn mcp_confirmation() -> Board {
    board("Requests from MCP servers").status(Status::Ready).of([
        says("Show a card when Claude Code or Codex forwards a server form. In full access, Codex automatically accepts requests with no fields."),
        section("Before sending").id("sending").of([
            says("The card and Review show the server name. Use the server’s icon, then artwork for its saved address, then the plug. The server supplies the message, question and choices."),
            holder("window", client_transcript::on_boards::approval_window()).of([scene("approval").window().cut(0, 0, 2208, 860), conversation()]),
        ]),
        review(),
        section("One required choice").id("variants").of([
            says("For a single required choice, show the first answer beside an arrow that opens the rest. Choosing an answer sends it immediately. If the first answer won’t fit, Choose opens all the answers. Long answers wrap in the menu. Decline refuses the request and the close button cancels it."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("On desktop").of([sample("beside", Confirmation::Mail)]),
                part("On a phone").of([each([Combination::PHONE]).down([Width::Compact]).draws(phone)]),
                part("A long first answer").of([each([Combination::PHONE]).down([Width::Compact]).draws(sharing)]),
            ]),
        ]),
        section("Other requests").id("other").of([
            says("If the agent forwards a request without fields, show Confirm. Declining a form shares none of its values."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Delete a file").of([sample("files", Confirmation::Files)]),
                part("Archive a project").of([sample("simple", Confirmation::Simple)]),
            ]),
        ]),
        forms(),
        validation(),
        history(),
        multiple(),
    ])
}
