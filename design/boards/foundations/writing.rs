// How to recognise a draft, tell where typing goes and see what an action will change.
use board::prelude::*;
use client_ui::on_boards::{Comment, Drafts, Queue, Reply};

fn with_chat(title: &str, id: &str, drafts: Drafts, chat: &str) -> Part {
    part(title)
        .width(512)
        .of([holder(id, client_ui::on_boards::drafts(drafts)).of([reuse(id, holder("composer", client_transcript::on_boards::excerpt(154)).of([scene(chat)]))])])
}

fn file_lines(state: Comment) -> Part {
    match state {
        Comment::Writing | Comment::ReadingCode | Comment::Editing => scene("file-comment-draft").cut(0, 204, 512, 120),
        Comment::Saved => scene("file-comment-saved").cut(0, 264, 512, 120),
    }
}

fn in_file(title: &str, id: &str, state: Comment) -> Part {
    part(title)
        .width(512)
        .of([holder(id, client_ui::on_boards::drafts(Drafts::Code(state))).of([reuse(id, holder("lines", client_transcript::on_boards::excerpt(120)).of([file_lines(state)]))])])
}

fn placement() -> Part {
    section("Where does the frame go?").id("placement").of([
        says("Start with the words and the actions that belong to them. If the whole surface is one draft, give them a single frame. When writing is one step in a larger task, frame just the field."),
        stack().of([explained(
            "One surface for a prompt",
            "The first prompt and chat both use an inset fill with Card corners. Give the words room to grow between attachments and actions. Keep those actions in reach when the text scrolls.",
        )
        .id("composer")
        .of([scene("new-workspace-written").cut(284, 70, 752, 350).id("first-prompt")])]),
    ])
}

fn attachments() -> Part {
    section("Which files go with the prompt?").id("attachments").of([
        says("Keep the files above the words. Use a preview to identify an image and a chip for a filename. Keep a filename visible when a preview is unavailable."),
        stack().of([
            explained(
                "In the queue",
                "Match the preview to the small chip so the row stays compact. Editing changes only the words.",
            )
            .id("queued-files")
            .of([scene("queued-changing-narrow").id("queued-attachments")]),
            explained(
                "Before and after sending",
                "Keep draft attachments in the order they arrived. Align the tops so a file chip stays in place when you add a 64 px image preview. After sending, give each image 120 px and put file chips below the images. Only the draft has remove buttons.",
            )
            .id("chat-files")
            .of([scene("attachments").id("chat-attachments")]),
        ]),
    ])
}

fn boundaries() -> Part {
    section("What does Send include?").id("frames").of([
        says("Start with two filled fields. Move focus between them. Check which words go together, what Enter does and what stays after sending."),
        stack().of([
            explained(
                "A question and a message send separately",
                "The card groups the question and its actions. Give the answer Control corners and the standard field fill over the card. Sending either draft leaves the other intact.",
            )
            .id("separate")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                with_chat("Answering the question", "question", Drafts::Question, "writing-answer"),
                with_chat("Writing a chat message", "chat", Drafts::Chat, "writing-message"),
            ])]),
            explained(
                "Two fields can make one reply",
                "A written answer belongs to one question. A note applies to the whole proposal. Keep the chosen mark when focus moves. One Send covers both fields.",
            )
            .id("together")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                part("Answer · Enter adds a line")
                    .width(512)
                    .of([frame("answer", client_ui::on_boards::proposal_fields(Reply::Answer))]),
                part("Note · Enter sends the reply").width(512).of([frame("note", client_ui::on_boards::proposal_fields(Reply::Note))]),
            ])]),
        ]),
    ])
}

fn focus() -> Part {
    section("Where will typing go?").id("focus").of([
        says("Keep an unfinished edit recognisable when focus moves. Use a neutral control edge at rest, the same Body text in both states and a copper caret at the insertion point."),
        stack().of([
            explained(
                "Move the focus cue",
                "Use the soft copper field edge on the active answer or edit. Chat usually has focus, so keep its edge neutral while typing. Reserve the moving copper edge for dictation. Here all three prompts use the same model settings as chat.",
            )
            .id("blur")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                with_chat("Editing the second prompt", "editing", Drafts::Queued(Queue::Editing), "writing-above-chat"),
                with_chat("Back in chat · Edit still open", "elsewhere", Drafts::Queued(Queue::InChat), "writing-in-chat"),
            ])]),
            explained(
                "Keep actions with their words",
                "Expand one row. Enter saves it. Escape restores the original. Keep the chat draft intact. Show model details only where they differ from chat. Here the third prompt uses Sonnet.",
            )
            .id("return")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                with_chat("Original prompt", "before", Drafts::Queued(Queue::Waiting), "writing-in-chat"),
                with_chat("After Save", "after", Drafts::Queued(Queue::Saved), "writing-in-chat"),
            ])]),
        ]),
    ])
}

fn comments() -> Part {
    section("What stays after saving?").id("comments").of([
        says("Keep the words anchored to the code. In File and Diff, run the range line to the top of the comment. In Split Diff, keep the comment on its side when it fits. Use both columns for a mixed range or a crowded footer."),
        stack().of([
            explained(
                "The range outlasts focus",
                "The range shows what the draft refers to. Keep it when the caret moves into code. Only the focus edge and the shortcut follow the active field.",
            )
            .id("range")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                in_file("Writing on lines 23–27", "comment", Comment::Writing),
                in_file("Focus in the file", "inactive", Comment::ReadingCode),
            ])]),
            explained(
                "Let the writing cues go",
                "Keep the fill, first line and range label. Drop the guide, border and spare writing room. Add to chat stays visible. The menu offers Edit and Delete.",
            )
            .id("saved")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                in_file("Saved · Ready to add to chat", "saved-note", Comment::Saved),
                in_file("Edit · Restore the draft", "reopened", Comment::Editing),
            ])]),
        ]),
    ])
}

fn speech() -> Part {
    section("Where do spoken words go?").id("dictation").of([
        says("Every ordinary draft can take dictation. Keep secrets in a masked field with no dictation. The recording edge follows the field receiving speech. It responds to sound."),
        stack().of([
            explained(
                "Keep live words with the draft",
                "Show incoming speech below the typed words in muted Body. Keep the latest words visible as they wrap. Use the draft’s action space for Cancel and Stop.",
            )
            .id("live")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                part("Typing").of([scene("writing-typed").id("typed")]),
                part("Listening").of([scene("writing-listening").id("listening")]),
            ])]),
            explained(
                "Finish the recording before sending",
                "Stop adds the final words to the draft. Escape discards the recording and keeps the earlier text. Restore the usual actions either way. Sending still takes a separate action.",
            )
            .id("finish")
            .of([across().align(Align::Start).gap(Space::XXLarge).of([
                part("Stop · Review the words").of([scene("writing-finished").id("stopped")]),
                part("Escape · Keep the original").of([scene("writing-canceled").id("canceled")]),
            ])]),
        ]),
    ])
}

pub fn writing() -> Board {
    board("Writing").status(Status::Ready).of([
        says("Make it clear where to write, which words each action affects and what stays when you move on."),
        placement(),
        attachments(),
        boundaries(),
        focus(),
        comments(),
        speech(),
    ])
}
