use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::client::{ClientRequest, attachments, drafts};
use protocol::model::NewWorkspaceDraftToKeep;

use super::asked;

#[test]
fn every_request_about_attachments_keeps_its_form() {
    let data = || AttachmentBytes::new(b"ok".to_vec());
    let add = ClientRequest::AttachmentAdd(attachments::AttachmentAdd {
        chat_id: "s".into(),
        id: "a1".into(),
        name: "build.log".into(),
        media_type: MediaType::Text,
        data: data(),
    });
    asked(
        add,
        r#"{"method":"attachment_add","session_id":"s","id":"a1","name":"build.log","media_type":"text/plain","data":"b2s="}"#,
    );
    asked(
        ClientRequest::AttachmentRead(attachments::AttachmentRead { chat_id: "s".into(), id: "a1".into() }),
        r#"{"method":"attachment_read","session_id":"s","id":"a1"}"#,
    );
    let range = attachments::AttachmentReadRange { chat_id: "s".into(), id: "a1".into(), start: 4096, length: 1024 };
    asked(
        ClientRequest::AttachmentReadRange(range),
        r#"{"method":"attachment_read_range","session_id":"s","id":"a1","start":4096,"length":1024}"#,
    );
    asked(
        ClientRequest::AttachmentRemove(attachments::AttachmentRemove { chat_id: "s".into(), id: "a1".into() }),
        r#"{"method":"attachment_remove","session_id":"s","id":"a1"}"#,
    );
}

#[test]
fn every_request_about_the_new_workspace_dialog_keeps_its_form() {
    let dialog = || NewWorkspaceDraftToKeep {
        text: "fix the login".into(),
        files: vec!["f1".into()],
        provider: Some("local".into()),
        ..Default::default()
    };
    asked(
        ClientRequest::NewWorkspaceDraftKeep(drafts::NewWorkspaceDraftKeep { draft: dialog() }),
        r#"{"method":"new_workspace_draft_keep","draft":{"text":"fix the login","files":["f1"],"provider":"local"}}"#,
    );
    let file = drafts::NewWorkspaceDraftFileAdd {
        id: "f1".into(),
        name: "notes.txt".into(),
        media_type: MediaType::Text,
        data: AttachmentBytes::new(b"ok".to_vec()),
    };
    asked(
        ClientRequest::NewWorkspaceDraftFileAdd(file),
        r#"{"method":"new_workspace_draft_file_add","id":"f1","name":"notes.txt","media_type":"text/plain","data":"b2s="}"#,
    );
    asked(
        ClientRequest::NewWorkspaceDraftFileRead(drafts::NewWorkspaceDraftFileRead { id: "f1".into() }),
        r#"{"method":"new_workspace_draft_file_read","id":"f1"}"#,
    );
    asked(
        ClientRequest::NewWorkspaceDraftFileRemove(drafts::NewWorkspaceDraftFileRemove { id: "f1".into() }),
        r#"{"method":"new_workspace_draft_file_remove","id":"f1"}"#,
    );
}

#[test]
fn a_question_draft_and_its_answer_name_the_group_in_the_chat() {
    let answer = drafts::ChatQuestionAnswers {
        id: "s".into(),
        question_id: "q".into(),
        answers: vec![protocol::capability::asking::QuestionAnswer::default()],
    };
    asked(
        ClientRequest::ChatQuestionDraft(drafts::ChatQuestionDraft { change: answer.clone(), typed_at_ms: 42 }),
        r#"{"method":"chat_question_draft","id":"s","question_id":"q","answers":[{}],"typed_at_ms":42}"#,
    );
    asked(
        ClientRequest::ChatQuestionAnswer(answer),
        r#"{"method":"chat_question_answer","id":"s","question_id":"q","answers":[{}]}"#,
    );
}
