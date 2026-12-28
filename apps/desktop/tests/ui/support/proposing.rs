use gpui_kit::SharedString;
use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::model::{Proposed, Recommendation};
use protocol::worker::{ReadToolFiles, ToolFile, ToolFiles};
use serde_json::json;
use test_hub::{TestHub, WorkerAnswer};

use super::{Ui, call_in_chat};

/// The ID of its line's proposal chip, once that shows.
pub(crate) fn a_proposal(hub: &TestHub, ui: &mut Ui<'_>) -> SharedString {
    proposing(hub, ui, "Trains wait a minute.", None)
}

pub(crate) fn proposing(
    hub: &TestHub,
    ui: &mut Ui<'_>,
    context: &str,
    file: Option<(&str, MediaType, Vec<u8>)>,
) -> SharedString {
    let mut proposed = spec_screens::proposal_chats::proposed();
    proposed.context = context.into();
    proposed.questions[0].details.clear();
    proposed.questions[0].options.truncate(2);
    if let Some((path, media_type, bytes)) = file {
        let size_bytes = u64::try_from(bytes.len()).unwrap();
        let attachment = Attachment { id: "att-file".into(), name: path.into(), media_type, size_bytes };
        let contents = NewAttachment { attachment, data: AttachmentBytes::new(bytes) };
        let file = ToolFile { path: path.into(), contents };
        hub.on_worker_request(move |_: &ReadToolFiles| {
            Some(WorkerAnswer::Now(Ok(ToolFiles { files: vec![file.clone()] })))
        });
    }
    let (chat, arguments) = (ui.active_chat(), arguments(&proposed));
    hub.queue_turn(move |mut turn| {
        let arguments = arguments.clone();
        async move {
            call_in_chat(&turn, "propose", arguments).await.expect("the hub takes the proposal");
            turn.say("done");
        }
    });
    ui.paste_text("propose");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("done"));
    ui.wait("the proposal's record", |ui| !ui.view().records().proposals(&chat).is_empty());
    let open = SharedString::from(format!("open-proposal/{}", ui.view().records().proposals(&chat)[0].id));
    ui.wait("the line's proposal chip", |ui| ui.has(open.clone()));
    open
}

/// As an agent writes it to the tool that proposes it.
fn arguments(proposed: &Proposed) -> serde_json::Value {
    let questions = proposed.questions.iter().map(|question| {
        let options = question.options.iter().map(|option| {
            let mut written = json!({
                "label": option.label, "description": option.description, "body": option.body,
            });
            if let Some(letter) = option.letter {
                written["letter"] = letter.to_string().into();
            }
            written
        });
        let mut written = json!({
            "header": question.header, "question": question.text, "details": question.details,
            "options": options.collect::<Vec<_>>(),
        });
        if let Some(Recommendation { option, why }) = &question.recommended {
            written["recommended"] = question.letter(*option).unwrap().to_string().into();
            written["why"] = why.as_str().into();
        }
        written
    });
    json!({"title": proposed.title, "context": proposed.context, "questions": questions.collect::<Vec<_>>()})
}
