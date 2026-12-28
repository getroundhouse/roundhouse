use protocol::client::agent::SessionCompact;
use protocol::client::{ClientRequest, sessions};
use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::{Prompt, PromptFrom};

use super::super::keeps_its_form;
use super::asked;

#[test]
fn compacting_with_an_id_keeps_its_form() {
    let compact = SessionCompact { id: "s".into(), client_msg_id: Some("m".into()), keeping: None };
    asked(ClientRequest::SessionCompact(compact), r#"{"method":"session_compact","id":"s","client_msg_id":"m"}"#);
}

#[test]
fn retrying_with_fresh_context_names_the_reply_it_follows() {
    asked(
        ClientRequest::SessionRetryFresh(sessions::SessionRetryFresh { id: "s".into(), reply_seq: Seq::new(9) }),
        r#"{"method":"session_retry_fresh","id":"s","reply_seq":9}"#,
    );
    keeps_its_form(
        &EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Continue"), from: PromptFrom::FreshContext },
        r#"{"type":"user_prompt","client_msg_id":null,"text":"Continue","from":{"from":"fresh_context"}}"#,
    );
}
