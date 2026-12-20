// Snapshots from one conversation about an image that no longer builds.
use board::prelude::*;
use client_transcript::on_boards::{Entry, History, Placement};
use client_ui::on_boards::{ImageChange, Reason};

fn live(id: &'static str, entry: Entry) -> Part {
    frame(id, client_transcript::on_boards::entry(entry))
}

fn change(id: &'static str) -> Part {
    frame(id, client_ui::on_boards::project_image_approval(ImageChange::Fix, Reason::InReview))
}

fn question_in_chat() -> Part {
    section("A question in the conversation").id("asking").of([
        says("The question keeps its answer choices in the chat. The composer is free for a separate message."),
        holder("ask", client_transcript::on_boards::approval_chat(Placement::InChat, 112)).of([
            stack().width(944).pad_x(Space::XLarge).pad_y(Space::Small).gap(Space::Large).of([
                frame("ask-prompt", client_transcript::on_boards::yours("Can you work out why the Linux image stopped building?")),
                frame("ask-read", client_transcript::call_line("read", Lucide::FileText, "Read the build log and image script")),
            ]),
            live("choice", Entry::Question),
            scene("working-background").window().cut(569, 678, 928, 182),
        ]),
    ])
}

fn review() -> Part {
    section("Where the answer goes").id("conversation").of([
        says("Review brings you back to the script. You can only approve it there. The composer shows a separate draft during dictation, with the line held still."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("While you look back").of([holder("away", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 514)).of([
                stack().width(944).pad_x(Space::XLarge).pad_y(Space::Small).gap(Space::Large).of([
                    frame("request", client_transcript::on_boards::yours("Can you work out why the Linux image stopped building?")),
                    frame("agreed", client_transcript::on_boards::history(History::BeforeChange)),
                ]),
                holder("indicator", look::on_boards::transcript_card()).of([frame(
                    "waiting",
                    client_transcript::on_boards::waiting_to_review("Approval needed", "Save the base image script and rebuild"),
                )]),
                scene("dictation"),
            ])]),
            part("Back at the change").of([holder("review", client_transcript::on_boards::approval_chat(Placement::InChat, 112)).of([
                stack().width(944).pad_x(Space::XLarge).pad_y(Space::Small).gap(Space::Large).of([
                    frame("prompt", client_transcript::on_boards::yours("Show me the smallest fix you’d make to the image script.")),
                    frame("read", client_transcript::call_line("read", Lucide::FileText, "Read the build log and image script")),
                ]),
                change("update"),
                scene("dictation"),
            ])]),
        ]),
    ])
}

fn documents() -> Part {
    section("A plan can be many screens long").id("documents").of([
        says("Keep a link to the plan where Claude asked. Review plan opens a workspace tab at the start of the document. The outline follows its headings. Only the document scrolls. Closing it leaves the question open. Review from above the composer returns directly to the plan."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            stack().gap(Space::XLarge).of([
                part("In the conversation").of([
                    says("Excerpt the first paragraph when there is one. For code or a diagram, use just the title. With no headings, use Plan as the title and omit the outline.").width(620),
                    stack().id("invitation").width(680).fill(Color::pane()).ink(Color::text()).pad(Space::XLarge).gap(Space::Large).of([
                        frame(
                            "request-plan",
                            client_transcript::on_boards::yours("Plan a fix for the Linux image build. Cover both repositories and what happens if the rebuild fails."),
                        ),
                        frame("log", client_transcript::call_line("log", Lucide::FileText, "Read the build log and image script")),
                        live("read-plan", Entry::Plan),
                    ]),
                ]),
                part("After approval").of([
                    says("Open returns to the plan you approved, even if the agent later edits the file. The actions are gone.").width(620),
                    stack()
                        .id("later")
                        .width(680)
                        .fill(Color::pane())
                        .ink(Color::text())
                        .pad(Space::XLarge)
                        .of([frame("past", client_transcript::on_boards::history(History::AfterChange))]),
                ]),
            ]),
            part("Partway through review").of([stack().id("reading").width(1120).of([frame("reader", client_transcript::on_boards::plan_tab())])]),
        ]),
    ])
}

fn today() -> Part {
    section("In the app today").id("today").of([
        says("Compare the current plan, tool approval and question flows. A compaction opens at a rule. An account choice and a proposal that opens in its own tab appear at the end."),
        grid(2).gap(Space::XXLarge).of([
            scene("plan-approval").window(),
            scene("approval").window(),
            scene("question").window(),
            scene("question-answered").window(),
            scene("request-failed").window(),
            scene("retrying").window(),
            scene("compacted-summary").window(),
            scene("approval-denied").window(),
            scene("proposal-tab").window(),
            scene("reply-diagram").window(),
            scene("chat-needs-an-account-every-one-out").window(),
            scene("proposal-line").window(),
        ]),
    ])
}

pub fn transcript_cards() -> Board {
    board("Review in the transcript").status(Status::Exploring).of([
        says("How you return to a request, review a change and open a plan. The amber indicator above the composer points back to a request outside the visible conversation."),
        decided(
            "2026-12-13",
            "Keep the divider where the agent compacted its context. It marks a boundary in the conversation without asking for a response. When a summary is available, the divider opens to it in the existing chat card.",
        )
        .name("Compaction"),
        stack().id("exploration").of([question_in_chat(), review(), documents()]),
        today(),
    ])
}
