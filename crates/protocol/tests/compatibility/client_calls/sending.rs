use protocol::client::agent::{PromptSent, SessionCompact, SessionSend, SessionSubmit};
use protocol::client::{ClientRequest, ClientResponse, sessions};
use protocol::event::EventBody;
use protocol::fixtures;
use protocol::model::Seq;
use protocol::prompt::{Prompt, PromptFrom};

use super::super::keeps_its_form;
use super::{answered, asked};

#[test]
fn sending_now_or_compacting_and_what_came_of_it_keep_their_form() {
    let typed = SessionSend { id: "s".into(), client_msg_id: "m".into(), prompt: Prompt::new("/compact The API") };
    let compact = SessionCompact { id: "s".into(), client_msg_id: Some("m".into()), keeping: None };
    let answer = |sent| ClientResponse::PromptSent(sent);

    asked(
        ClientRequest::SessionSend(typed),
        r#"{"method":"session_send","id":"s","client_msg_id":"m","text":"/compact The API"}"#,
    );
    let selected = SessionSubmit {
        id: "s".into(),
        client_msg_id: "m".into(),
        delivery: protocol::model::QueueDelivery::Queue,
        prompt: Prompt::new("review")
            .with_selection(protocol::prompt::ModelSelection::execution(&fixtures::session("s"))),
    };
    asked(
        ClientRequest::SessionSubmit(selected),
        r#"{"method":"session_submit","id":"s","client_msg_id":"m","delivery":"queue","selection":{"agent":"claude","model":"opus","effort":"xhigh","speed":"standard"},"text":"review"}"#,
    );
    asked(ClientRequest::SessionCompact(compact), r#"{"method":"session_compact","id":"s","client_msg_id":"m"}"#);
    answered(
        answer(PromptSent::Recorded { seq: Seq::new(3), duplicate: false }),
        r#"{"result":"prompt_sent","kind":"recorded","seq":3,"duplicate":false}"#,
    );
    let queued = serde_json::to_string(&answer(PromptSent::Queued { session: Box::new(fixtures::session("s")) }));
    assert!(queued.unwrap().starts_with(r#"{"result":"prompt_sent","kind":"queued","session":{"id":"s","#));
}

/// From a newer hub.
#[test]
fn what_became_of_a_prompt_that_this_build_doesnt_know_reads_as_unknown() {
    let sent = r#"{"kind":"held_by_the_agent","made_up":1}"#;

    assert_eq!(serde_json::from_str::<PromptSent>(sent).unwrap(), PromptSent::Unknown);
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
