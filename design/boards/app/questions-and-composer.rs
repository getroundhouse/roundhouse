// Keep the composer available while an agent waits for an answer.
use board::prelude::*;
use client_transcript::on_boards::{Answer, PastQuestion, Placement, QuestionView, Withdrawn};
use client_ui::CardLocation;
use client_ui::on_boards::{Reminders, TrayContents};

fn badge_reminder(location: CardLocation) -> Part {
    holder("reminder", look::on_boards::transcript_card()).of([frame("jump", client_transcript::on_boards::badge_reminder(location))])
}

fn questions_on_phone(_: Combination, _: Width) -> Part {
    across().id("phone-states").gap(Space::XXLarge).align(Align::Start).of([
        holder("phone-question", client_transcript::on_boards::approval_chat(Placement::InChat, 240)).of([
            scene("phone/chat-working").cut(0, 0, 402, 240),
            frame("phone-choice", client_transcript::on_boards::badge_question(None)),
            scene("phone/chat-steering").cut(0, 707, 402, 167),
        ]),
        holder("phone-away", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 600)).of([
            scene("phone/goal-review").cut(0, 0, 402, 600),
            badge_reminder(CardLocation::Above),
            scene("phone/chat-steering").cut(0, 707, 402, 167),
        ]),
    ])
}

fn while_working() -> Part {
    section("A question while the agent works").id("while-working").of([
        says("You’ve selected Status only. The agent keeps reading code while you type or dictate a separate message. You can send that message and come back to the question later."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("At the question").of([holder("desk-question", client_transcript::on_boards::approval_chat(Placement::InChat, 180)).of([
                scene("steered").window().cut(561, 80, 944, 180),
                frame("desk-choice", client_transcript::on_boards::badge_question(None)),
                scene("dictation"),
            ])]),
            part("Reading earlier messages").of([holder("desk-away", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 525)).of([scene("goal-review").window().cut(561, 80, 944, 525), badge_reminder(CardLocation::Below), scene("dictation")])]),
        ]),
        says("Show Review as soon as either end of the question card scrolls out of view. It jumps to the top of the card. Keep the answer buttons within reach while they fit. The draft and your selection stay put."),
        says("If the card is taller than the chat, hide Review while the card fills the chat, including the small gap above the card after a jump. Show it again when the card starts to scroll away."),
        each([Combination::PHONE]).down([Width::Compact]).draws(questions_on_phone),
        part("After sending a separate message").of([
            says("Sending the message clears the composer. Your answer stays selected until you send it, skip the question, another agent answers or the asking agent withdraws the card."),
            holder("desk-window", client_transcript::on_boards::approval_window()).of([
                scene("steered").window().cut(0, 0, 2208, 860),
                holder("desk-steer", client_transcript::on_boards::approval_chat(Placement::InChat, 96)).of([
                    scene("steered").window().cut(561, 80, 944, 96),
                    frame(
                        "steering",
                        client_transcript::on_boards::badge_question(Some("In the sidebar, let the name shrink and keep the badge visible.")),
                    ),
                    scene("steered").window().cut(569, 678, 928, 182),
                ]),
            ]),
        ]),
    ])
}

fn answer_sample(label: &str, id: &'static str, answer: Answer, width: u16) -> Part {
    part(label).of([reuse(
        id,
        stack()
            .id("sample")
            .width(width)
            .fill(Color::pane())
            .ink(Color::text())
            .of([frame("answer", client_transcript::on_boards::answer(answer))]),
    )])
}

fn kinds() -> Part {
    section("Ways to answer").id("answers").of([
        says("Pick one numbered option or check several boxes. When there’s a Write button, you can also use your own words, alone or alongside a choice."),
        says("Show the same plain Recommended badge as in a proposal beside the option the agent suggests. Several checkboxes can have the badge. Only your own picks get a checkmark."),
        stack().id("choices").gap(Space::XLarge).align(Align::Start).of([
            answer_sample("Before choosing", "unselected", Answer::Unselected, 896),
            answer_sample("Pick one of the options", "picked", Answer::FixedChoices, 896),
            answer_sample("Your own answer instead", "custom", Answer::Custom, 896),
            answer_sample("Several choices and a note", "with-text", Answer::WithText, 896),
            answer_sample("A question with no options", "empty", Answer::Empty, 896),
            answer_sample("Ready to send", "written", Answer::Written, 896),
            answer_sample("A decision about the guide", "guide", Answer::Guide, 896),
        ]),
    ])
}

fn dictation() -> Part {
    section("Dictating an answer").id("dictating-answer").of([
        says("The question is the title. An optional explanation goes below it. A written answer starts with room for two lines and grows to six. In a longer answer, scroll the older words away first."),
        stack().id("speech").gap(Space::XXLarge).of([
            answer_sample("While speaking", "listening", Answer::Listening, 512),
            answer_sample("After releasing Space", "dictated", Answer::Dictated, 512),
        ]),
        says("Keep the latest live words in view as they wrap. The selected options stay put. Release Space to review the answer before sending. Escape restores the previous draft. On the phone, use the keyboard to dictate."),
    ])
}

fn answered(view: QuestionView, width: u16, gap: Space) -> Part {
    stack().id("rows").width(width).pad(Space::Large).gap(gap).fill(Color::pane()).ink(Color::text()).of([
        frame("choice", client_transcript::on_boards::past_question(PastQuestion::Choice, view)),
        frame("written", client_transcript::on_boards::past_question(PastQuestion::Written, view)),
    ])
}

fn answered_on_phone(_: Combination, _: Width) -> Part {
    answers_at(402)
}

fn answers_at(width: u16) -> Part {
    stack().gap(Space::XLarge).of([
        reuse("closed", answered(QuestionView::Closed, width, Space::Small)),
        reuse("opened", answered(QuestionView::Open, width, Space::Large)),
    ])
}

fn after_answering() -> Part {
    section("After answering").id("after-answering").of([
        says("Keep the question first so a short answer still makes sense. Follow it with “You chose” for a selection or “You wrote” for a written answer. On a phone the answer has its own line."),
        says("Open the line to read the full question, its explanation and the answer. Keep the option labels as written in both views. The Recommended badge belongs only on the open question card."),
        across()
            .gap(Space::XXLarge)
            .align(Align::Start)
            .of([answers_at(776), each([Combination::PHONE]).down([Width::Compact]).draws(answered_on_phone)]),
        part("Skipped or answered by another chat").of([
            stack().width(776).fill(Color::pane()).ink(Color::text()).pad(Space::Large).gap(Space::Large).of([
                frame("skipped-one", client_transcript::on_boards::past_question(PastQuestion::Skipped, QuestionView::Closed)),
                frame("by-chat", client_transcript::on_boards::past_question(PastQuestion::ByChat, QuestionView::Closed)),
            ]),
            says("The name beside an answer from another chat opens that chat."),
        ]),
    ])
}

fn withdrawn_at(width: u16) -> Part {
    stack()
        .id("withdrawn")
        .gap(Space::XLarge)
        .align(Align::Start)
        .of([reuse("one", withdrawal(width, Withdrawn::Single)), reuse("many", withdrawal(width, Withdrawn::Together))])
}

fn withdrawal(width: u16, example: Withdrawn) -> Part {
    stack().id("history").width(width).pad(Space::Large).gap(Space::Large).fill(Color::pane()).ink(Color::text()).of([
        frame("withdrawn-closed", client_transcript::on_boards::withdrawn_question(example, QuestionView::Closed)),
        frame("withdrawn-open", client_transcript::on_boards::withdrawn_question(example, QuestionView::Open)),
    ])
}

fn withdrawn_on_phone(_: Combination, _: Width) -> Part {
    withdrawn_at(402)
}

fn withdrawn() -> Part {
    section("When the agent withdraws a card").id("withdrawal").of([
        says("Keep the first question in the chat with the count of any others and mark it Withdrawn. Remove the card from Review."),
        says("Open the line to read the questions together above the agent’s reason. One reason applies to the whole card."),
        across()
            .gap(Space::XXLarge)
            .align(Align::Start)
            .of([withdrawn_at(776), each([Combination::PHONE]).down([Width::Compact]).draws(withdrawn_on_phone)]),
    ])
}

fn pages(width: u16) -> Part {
    stack().id("pages").gap(Space::XLarge).align(Align::Start).of([
        answer_sample("First question", "first", Answer::First, width),
        answer_sample("Second question", "second", Answer::Second, width),
        answer_sample("Send two and skip the third", "partial", Answer::ThirdBlank, width),
        answer_sample("Or answer all three", "complete", Answer::Complete, width),
    ])
}

fn phone_pages(_: Combination, _: Width) -> Part {
    across().gap(Space::XXLarge).align(Align::Start).of([
        pages(370),
        stack().gap(Space::XLarge).of([
            holder("together-in-chat", client_transcript::on_boards::approval_chat(Placement::InChat, 240)).of([
                scene("phone/chat-working").cut(0, 0, 402, 240),
                frame("step-two", client_transcript::on_boards::answer(Answer::Second)),
                draft(),
            ]),
            answer_sample("Several choices and a note", "note-phone", Answer::WithText, 370),
            answer_sample("A decision about the guide", "long-question", Answer::Guide, 370),
            answer_sample("After keyboard dictation", "spoken", Answer::Dictated, 370),
        ]),
    ])
}

fn together() -> Part {
    section("Three questions asked together").id("together").of([
        says("The arrows move within one card. Where you can write, the field stays with the options. Each answer stays put while you look at the others. Send submits the whole card. Its label counts answers, so two checked boxes on one page count once."),
        across()
            .gap(Space::XXLarge)
            .align(Align::Start)
            .of([pages(896), each([Combination::PHONE]).down([Width::Compact]).draws(phone_pages)]),
        part("After sending").of([stack().id("replies").width(776).fill(Color::pane()).ink(Color::text()).pad(Space::Large).gap(Space::Large).of([
            frame("two-answers", client_transcript::on_boards::past_question(PastQuestion::Together(2), QuestionView::Closed)),
            frame("three-answers", client_transcript::on_boards::past_question(PastQuestion::Together(3), QuestionView::Closed)),
            frame("skipped", client_transcript::on_boards::past_question(PastQuestion::Together(0), QuestionView::Closed)),
            frame("partial-open", client_transcript::on_boards::past_question(PastQuestion::Together(2), QuestionView::Open)),
        ])]),
        says("Count each question once. Open the line to see every question in order, including those skipped."),
    ])
}

fn shortcut(count: &'static str, title: &'static str, location: CardLocation) -> Part {
    holder("shortcut", look::on_boards::transcript_card()).of([frame("destination", client_transcript::on_boards::review_at(count, title, location))])
}

fn draft() -> Part {
    scene("phone/chat-steering").cut(0, 707, 402, 167)
}

fn navigate(_: Combination, _: Width) -> Part {
    across().id("navigation").gap(Space::XLarge).align(Align::Start).of([
        part("Three questions above").of([holder("all-away", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 600)).of([
            scene("phone/goal-review").cut(0, 0, 402, 600),
            reuse("oldest", shortcut("3 questions", "What should the PR badge show?", CardLocation::Above)),
            draft(),
        ])]),
        part("Review jumps to the first").of([holder("at-first", client_transcript::on_boards::approval_chat(Placement::InChat, 240)).of([
            scene("phone/chat-working").cut(0, 0, 402, 240),
            stack().width(370).gap(Space::Large).of([
                frame("selected", client_transcript::on_boards::answer(Answer::Selected)),
                frame(
                    "read-data",
                    client_transcript::call_line("data", Lucide::FileText, "Read").chip(look::chip(ChipKind::File, ChipSize::Regular, "workspace.rs")),
                ),
                frame(
                    "read-sidebar",
                    client_transcript::call_line("sidebar", Lucide::FileText, "Read").chip(look::chip(ChipKind::File, ChipSize::Regular, "sidebar.rs")),
                ),
            ]),
            reuse("next", shortcut("2 more questions", "Where should the badge appear?", CardLocation::Below)),
            draft(),
        ])]),
        part("After answering the second").of([holder("at-third", client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
            scene("phone/chat-working").cut(0, 0, 402, 106),
            stack().width(370).gap(Space::Large).of([
                frame("answered-places", client_transcript::on_boards::past_question(PastQuestion::Places, QuestionView::Closed)),
                frame(
                    "read-badge",
                    client_transcript::call_line("read-badge", Lucide::FileText, "Read").chip(look::chip(ChipKind::File, ChipSize::Regular, "badge.rs")),
                ),
                frame("draft-tooltip", client_transcript::on_boards::answer(Answer::Written)),
                frame(
                    "read-hub",
                    client_transcript::call_line("hub", Lucide::FileText, "Read").chip(look::chip(ChipKind::File, ChipSize::Regular, "github.rs")),
                ),
                frame("reading", client_transcript::on_boards::working("42.8s", None)),
            ]),
            reuse("return", shortcut("1 more question", "What should the PR badge show?", CardLocation::Above)),
            draft(),
        ])]),
    ])
}

fn separate() -> Part {
    section("Three questions asked separately").id("separate").of([
        says("Each question stays where it was asked. One row above the composer counts the questions on cards partly or entirely out of view. Review jumps to the oldest, then the next in the conversation. From the last it goes back to the first."),
        each([Combination::PHONE]).down([Width::Compact]).draws(navigate),
        part("At the second question on desktop").of([holder("at-second", client_transcript::on_boards::approval_chat(Placement::InChat, 180)).of([
            scene("steered").window().cut(561, 80, 944, 180),
            frame("locations", client_transcript::on_boards::answer(Answer::Several)),
            reuse("later", shortcut("2 more questions", "What should the tooltip say?", CardLocation::Below)),
            scene("dictation"),
        ])]),
        says("Here one question is above and one is below. The arrow points to the next one. Send or Skip settles only the card you’re on. When as much of each remaining card as fits is in view, the shortcut disappears."),
    ])
}

fn mixed_on_phone(_: Combination, _: Width) -> Part {
    across().id("mixed").gap(Space::XLarge).align(Align::Start).of([
        part("Inside the group").of([holder("at-group", client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
            scene("phone/chat-working").cut(0, 0, 402, 106),
            stack().width(370).gap(Space::Large).of([
                frame(
                    "read-places",
                    client_transcript::call_line("places", Lucide::FileText, "Read").chip(look::chip(ChipKind::File, ChipSize::Regular, "sidebar.rs")),
                ),
                frame("group-page", client_transcript::on_boards::answer(Answer::Second)),
            ]),
            reuse("outside", shortcut("1 more question", "What should the PR title be?", CardLocation::Below)),
            draft(),
        ])]),
        part("At the separate question").of([holder("at-title", client_transcript::on_boards::approval_chat(Placement::InChat, 106)).of([
            scene("phone/chat-working").cut(0, 0, 402, 106),
            stack().width(370).gap(Space::Large).of([
                frame(
                    "review-changes",
                    client_transcript::call_line("changes", Lucide::GitBranch, "Check the current branch").pill("git status -sb"),
                ),
                frame("pr-title", client_transcript::on_boards::answer(Answer::PrTitle)),
                frame("test", client_transcript::call_line("test", Lucide::Terminal, "Run the sidebar tests")),
                frame("testing", client_transcript::on_boards::working("48.1s", None)),
            ]),
            reuse("inside", shortcut("3 more questions", "Where should the badge appear?", CardLocation::Above)),
            draft(),
        ])]),
    ])
}

fn mixed() -> Part {
    section("A group and a separate question").id("mixed-asks").of([
        says("You’ve drafted two answers when the agent asks about the title. Review jumps to that question. All three questions in the group stay open. Review brings you back to page two with both answers intact. Skip all 3 leaves the title alone."),
        each([Combination::PHONE]).down([Width::Compact]).draws(mixed_on_phone),
        part("Both cards in view on desktop").of([holder("both-visible", client_transcript::on_boards::approval_chat(Placement::InChat, 96)).of([
            scene("steered").window().cut(561, 80, 944, 96),
            stack().width(896).gap(Space::Large).of([
                frame("group-start", client_transcript::on_boards::answer(Answer::Start)),
                frame("other-ask", client_transcript::on_boards::answer(Answer::PrTitle)),
            ]),
            scene("steered").window().cut(569, 678, 928, 182),
        ])]),
    ])
}

fn blocked_phone(id: &str, which: Reminders) -> Part {
    reuse(
        id,
        holder("phone", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 600).composer_height(143)).of([
            scene("phone/goal-review").cut(0, 0, 402, 600),
            frame("row", client_ui::on_boards::goal_and_questions(which)),
            scene("phone/goal-review").cut(0, 731, 402, 143),
        ]),
    )
}

fn running_phone(_: Combination, _: Width) -> Part {
    holder("running-goal", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 540).composer_height(188)).of([
        scene("phone/goal").cut(0, 0, 402, 540),
        frame("running-row", client_ui::on_boards::goal_and_questions(Reminders::Running)),
        scene("phone/goal").cut(0, 686, 402, 188),
    ])
}

fn layered_phone(_: Combination, _: Width) -> Part {
    stack().gap(Space::XLarge).of([
        across()
            .gap(Space::XLarge)
            .align(Align::Start)
            .of([blocked_phone("questions-front", Reminders::QuestionsInFront), blocked_phone("goal-front", Reminders::GoalInFront)]),
        stack().id("swap").width(402).pad(Space::Large).gap(Space::XXLarge).fill(Color::pane()).ink(Color::text()).of([
            frame("first-questions", client_ui::on_boards::goal_and_questions(Reminders::QuestionsInFront)),
            frame("then-goal", client_ui::on_boards::goal_and_questions(Reminders::GoalInFront)),
        ]),
        part("On a narrower phone").of([stack()
            .id("narrow-swap")
            .width(375)
            .pad(Space::Large)
            .fill(Color::pane())
            .ink(Color::text())
            .of([frame("narrow-goal", client_ui::on_boards::goal_and_questions(Reminders::GoalInFront))])]),
    ])
}

fn desktop_reminders(id: &str, which: Reminders) -> Part {
    reuse(
        id,
        holder("chat", client_transcript::on_boards::approval_chat(Placement::AboveComposer, 432).composer_height(174)).of([
            scene("goal-review").window().cut(561, 173, 944, 432),
            stack()
                .id("reminders")
                .width(896)
                .fill(Color::pane())
                .ink(Color::text())
                .of([frame("controls", client_ui::on_boards::goal_and_questions(which))]),
            scene("goal-review").window().cut(569, 686, 928, 174),
        ]),
    )
}

fn goals() -> Part {
    section("A goal and questions in the same chat").id("goal-with-questions").of([
        says("Use a full-width reminder to lead back to something in the transcript, such as a question or a blocked goal. Keep a running goal, steps and queued prompts attached to the composer. Each can appear on its own."),
        part("While the goal runs on a phone").of([each([Combination::PHONE]).down([Width::Compact]).draws(running_phone)]),
        part("When the goal is blocked on desktop").of([
            says("Give each reminder its own row. Keep the goal closest to the composer. The question preview and Review sit above it."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([desktop_reminders("both", Reminders::Both), narrow_desktop("two", Reminders::Both)]),
        ]),
        part("When the goal is blocked on a phone").of([
            says("Tap the title behind to bring the other reminder forward. The cards never rotate on their own."),
            each([Combination::PHONE]).down([Width::Compact]).draws(layered_phone),
        ]),
    ])
}

fn narrow_desktop(id: &str, which: Reminders) -> Part {
    part("In a narrower chat").of([reuse(
        id,
        stack()
            .id("narrow")
            .width(584)
            .pad(Space::XLarge)
            .fill(Color::pane())
            .ink(Color::text())
            .of([frame("controls", client_ui::on_boards::goal_and_questions(which))]),
    )])
}

fn activity(id: &str, beside: TrayContents) -> Part {
    reuse(
        id,
        stack().id("sample").width(928).fill(Color::pane()).ink(Color::text()).of([
            stack()
                .id("rows")
                .width(928)
                .fill(Color::pane())
                .ink(Color::text())
                .of([frame("controls", client_ui::on_boards::active_goal(beside))]),
            running_composer(),
        ]),
    )
}

fn running_composer() -> Part {
    holder("composer", client_transcript::on_boards::excerpt(166)).of([scene("goal-active").cut(0, 56, 928, 166)])
}

fn active_goal() -> Part {
    section("Work above the composer").id("running-layout").of([
        says("The goal can last across turns. The steps can change independently. A queued prompt can run before the goal is met. Keep Pause on the goal, the count on the steps and the prompts nearest the composer."),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            part("Goal alone").of([activity("alone", TrayContents::Nothing)]),
            part("Goal and steps").of([activity("steps", TrayContents::Steps)]),
            part("Goal and questions").of([activity("questions", TrayContents::Questions)]),
            part("Questions, goal and steps").of([activity("before-queue", TrayContents::Both)]),
        ]),
    ])
}

fn queued_prompts() -> Part {
    section("Queued prompts").id("group").of([
        says("A new prompt appears next to the composer. The top prompt goes first. Keep one speech bubble and Queued beside the list. When the queue is on hold, keep the explanation across the full width."),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            part("One prompt on its own").of([activity("one", TrayContents::Single)]),
            part("One prompt with the goal and steps").of([activity("single", TrayContents::SingleWithSteps)]),
            part("Three prompts").of([activity("three", TrayContents::StepsAndQueue)]),
            part("With questions out of view").of([activity("all", TrayContents::All)]),
            part("No steps").of([activity("queue", TrayContents::Queue)]),
            part("No goal").of([activity("without-goal", TrayContents::NoGoal)]),
            part("Steps open, goal collapsed").of([activity("open", TrayContents::OpenSteps)]),
            part("Pointing at a queued prompt in a narrower chat").of([stack()
                .id("narrow")
                .width(584)
                .fill(Color::pane())
                .ink(Color::text())
                .of([frame("compact", client_ui::on_boards::active_goal(TrayContents::OverPrompt))])]),
        ]),
    ])
}

pub fn questions_and_composer() -> Board {
    board("Questions and the composer").status(Status::Ready).of([
        says("Answer a question where the agent asked it. Keep the composer available for another message, even with a question open."),
        across().align(Align::Start).of([
            stack().id("questions").of([while_working(), kinds(), dictation(), after_answering(), together(), withdrawn()]),
            stack().id("composer").of([separate(), mixed(), goals(), active_goal(), queued_prompts()]),
        ]),
    ])
}
