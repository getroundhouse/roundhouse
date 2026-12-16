use protocol::client::ClientResponse;
use protocol::model::OpenQuestion;

use super::keeps_its_form;

#[test]
fn a_saved_question_draft_identifies_the_group_and_its_place() {
    let fields = r#""session_id":"s","question_id":"q","seq":5,"place":3,"questions":[{"text":"Where?","choose":"one","typed":"yes","context":"Pick a branch."}],"draft":[{"typed":"main"}],"rev":7"#;
    let open: OpenQuestion = serde_json::from_str(&format!("{{{fields}}}")).unwrap();
    keeps_its_form(&ClientResponse::OpenQuestion(open), &format!(r#"{{"result":"open_question",{fields}}}"#));
}
