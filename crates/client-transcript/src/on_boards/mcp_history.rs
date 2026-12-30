use std::collections::BTreeMap;

use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _};
use look::on_boards::Undecided;
use protocol::capability::asking::ServerAnswer;
use serde_json::json;

use super::mcp_confirmation::{Confirmation, confirmation_request};
use super::mcp_forms::{ADDRESS, SUBJECT, ticket};
use super::questions::QuestionView;
use crate::rows::server_history::History;
use crate::server_card::markdown;

#[derive(Clone, Copy)]
pub enum ServerDecision {
    Confirmed,
    Chosen,
    Refused,
    Submitted,
    Cancelled,
    Expired,
}

pub fn server_history(decision: ServerDecision, view: QuestionView) -> Undecided {
    use ServerDecision::{Cancelled, Chosen, Confirmed, Expired, Refused, Submitted};
    let answer = match decision {
        Confirmed => Some(ServerAnswer::Accept { values: BTreeMap::new() }),
        Chosen => Some(ServerAnswer::Accept { values: [("delivery".into(), json!("send"))].into() }),
        Refused => Some(ServerAnswer::Decline),
        Submitted => Some(ServerAnswer::Accept {
            values: [("subject".into(), json!(SUBJECT)), ("reply".into(), json!(ADDRESS))].into(),
        }),
        Cancelled => Some(ServerAnswer::Cancel),
        Expired => None,
    };
    let request = match decision {
        Chosen | Expired => confirmation_request(Confirmation::Mail),
        Confirmed | Refused => confirmation_request(Confirmation::Files),
        Submitted | Cancelled => ticket(),
    };
    Undecided::new(move |window, cx| {
        let history = History { request: &request, answer: answer.as_ref(), open: matches!(view, QuestionView::Open) };
        let mark = crate::transcript::ServerMark::named(request.server.as_str());
        let line = history.line("history".into(), mark, |_| {}, window, cx);
        let details = history.open.then(|| history.details(markdown(&request.message, cx), window, cx));
        v_flex().child(line).children(details).into_any_element()
    })
}
