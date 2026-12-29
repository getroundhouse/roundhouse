use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::Effort;
use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures;
use protocol::model::{AgentKind, AttachmentId, Draft, ModelName, ProjectId};

use super::*;

fn on_the_hub() -> Attachment {
    Attachment {
        id: AttachmentId::from("kept"),
        name: "kept.txt".to_string(),
        media_type: MediaType::Text,
        size_bytes: 4,
    }
}

fn request() -> Request {
    let here = FileToSend::checked("here.txt", MediaType::Text, b"here".to_vec()).unwrap();
    let chosen = (Some(ModelName::named("opus")), Some(Effort::Xhigh));
    let prompt = Prompt::carrying("say:hi", vec![here]);
    let request = Request::new(ProjectId::from("r"), prompt, AgentKind::Claude, chosen, None);
    let mut made_of = request.made_of.clone();
    made_of.files.insert(0, on_the_hub().id);
    Request { coming_back: vec![on_the_hub()], made_of, ..request }
}

fn made(in_composer: bool, unsent: Option<UnsentPrompt>, unchosen: Option<ApiError>) -> NewWorkspaceMade {
    let mut session = fixtures::session("s");
    if in_composer {
        session.draft = Draft { text: "say:hi".to_string(), files: vec![on_the_hub()], ..Default::default() };
    }
    NewWorkspaceMade { workspace: fixtures::workspace("w"), session, unchosen, unsent }
}

fn made_by_the_hub(in_composer: bool, unchosen: bool) -> Made {
    let unchosen = unchosen.then(|| ApiError::new(ErrorCode::InvalidRequest, "not that effort"));
    let unsent = Some(UnsentPrompt { error: ApiError::new(ErrorCode::Internal, "it went wrong"), in_composer });
    taken(request(), Ok(made(in_composer, unsent, unchosen)))
}

#[test]
fn a_prompt_the_hub_made_it_with_and_couldnt_send_is_given_back_to_the_dialog_unless_its_in_the_composer() {
    let in_composer = made_by_the_hub(true, false).unsent.expect("it wasn't sent");
    assert!(in_composer.given_back.is_none(), "the composer has it");
    assert_eq!(in_composer.failed, Step::Prompt);

    let in_the_dialog = made_by_the_hub(false, false).unsent.expect("it wasn't sent");
    let given_back = in_the_dialog.given_back.expect("it's given back");
    assert_eq!(given_back.made_of.model, Some(ModelName::named("opus")));
    assert_eq!(given_back.prompt.text, "say:hi");
    assert_eq!(given_back.prompt.files.len(), 1, "the file the dialog had");
    assert_eq!(given_back.coming_back, [on_the_hub()]);
}

#[test]
fn a_chat_the_hub_couldnt_give_what_was_chosen_says_so() {
    let unchosen = made_by_the_hub(true, true).unsent.expect("it wasn't sent");

    assert_eq!(unchosen.failed, Step::Model);
    assert!(unchosen.error.to_string().contains("not that effort"), "{}", unchosen.error);
}

#[test]
fn a_hub_that_goes_away_while_making_it_isnt_said_to_have_failed_and_the_prompt_comes_back() {
    let made = taken(request(), Err(rrpc::Error::Disconnected.into()));

    assert!(!made.prompt_saved);
    let unsent = made.unsent.expect("it's given back");
    let said = unsent.failed.failed(&unsent.error);
    assert_eq!(said, "Tried to create the workspace, but the hub didn't respond.");
    assert!(unsent.given_back.is_some_and(|given_back| given_back.prompt.text == "say:hi"));
}

#[test]
fn creation_confirms_only_a_prompt_the_hub_accepted() {
    let accepted = |request| taken(request, Ok(made(false, None, None))).prompt_saved;
    let mut first = request();
    first.made_of.text = "  ".into();
    assert!(accepted(first));
    let mut empty = request();
    empty.made_of.text.clear();
    empty.made_of.files.clear();
    assert!(!accepted(empty));
    assert!(accepted(request()));
    assert!(!made_by_the_hub(true, false).prompt_saved);
    assert!(!made_by_the_hub(false, true).prompt_saved);
}
