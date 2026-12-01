use std::sync::Arc;
use std::time::Duration;

use client_core::stand_in_hub::Does;
use gpui_kit::{AppContext as _, Entity, TestAppContext};
use parking_lot::Mutex;
use protocol::client::proposals::ProposalAnswer;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome};
use protocol::model::{Choice, OptionPlace, Proposal, ProposalRevision, Response};

use super::super::ProposalView;
use super::super::answering::{ProposalRequest, Sending};

/// What a stand-in hub heard of proposals, with the folder its socket is in, which goes once the test lets go of this.
#[derive(Clone)]
pub(super) struct Heard {
    requests: Arc<Mutex<Vec<ProposalRequest>>>,
    _dir: Arc<tempfile::TempDir>,
}

impl Heard {
    pub(super) fn len(&self) -> usize {
        self.requests.lock().len()
    }
}

#[derive(Clone, Copy)]
pub(super) enum Hub {
    /// Refuses each request, as a hub that went away mid-request would.
    Refuses,
    /// Never answers, so what was sent stays on its way.
    Waits,
    Keeps,
}

pub(super) fn view_on(hub: Hub, cx: &mut TestAppContext) -> (Entity<ProposalView>, Heard) {
    let (hub, heard) = stand_in(hub, cx);
    let proposal = Arc::new(protocol::fixtures::proposal("p"));
    let view = cx.update(|cx| cx.new(|cx| ProposalView::new(proposal, hub, cx)));
    (view, heard)
}

pub(super) fn stand_in(hub: Hub, cx: &mut TestAppContext) -> (client_core::Hub, Heard) {
    // The hub answers on a thread of its own.
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let hearing = requests.clone();
    let client = client_core::stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        let sent = if let ClientRequest::ProposalAnswer(answer) = request {
            ProposalRequest::Answer(answer)
        } else if let ClientRequest::ProposalAnotherRound(round) = request {
            ProposalRequest::AnotherRound(round)
        } else {
            return Does::Nothing;
        };
        hearing.lock().push(sent);
        match hub {
            Hub::Refuses => {
                let refused = ApiError::new(ErrorCode::Internal, "the hub went away");
                Does::Answers(Box::new(ReplyOutcome::Error(refused)))
            }
            Hub::Waits => Does::Nothing,
            Hub::Keeps => {
                let kept = ClientResponse::Proposal(protocol::fixtures::proposal("p"));
                Does::Answers(Box::new(ReplyOutcome::Response(kept)))
            }
        }
    });
    (client_core::Hub::caught_up_on(&client), Heard { requests, _dir: Arc::new(dir) })
}

pub(super) fn sent_anything(view: &Entity<ProposalView>, cx: &mut TestAppContext) -> bool {
    view.read_with(cx, |view, _| !matches!(view.answering.sending, Sending::Idle))
}

pub(super) fn view(cx: &mut TestAppContext) -> (Entity<ProposalView>, Heard) {
    view_on(Hub::Refuses, cx)
}

pub(super) fn until_heard(count: usize, view: &Entity<ProposalView>, heard: &Heard, cx: &mut TestAppContext) {
    waiting::thread::until(Duration::from_secs(10), format!("the hub to hear {count}"), || {
        cx.run_until_parked();
        heard.len() >= count
    });
    waiting::thread::until(Duration::from_secs(10), "the view to hear how it went", || {
        cx.run_until_parked();
        view.read_with(cx, |view, _| !matches!(view.answering.sending, Sending::Going))
    });
}

pub(super) fn answers(asked: &Heard) -> Vec<ProposalAnswer> {
    let answer = |request: &ProposalRequest| match request {
        ProposalRequest::Answer(answer) => Some(answer.clone()),
        ProposalRequest::AnotherRound(_) => None,
    };
    asked.requests.lock().iter().filter_map(answer).collect()
}

pub(super) fn responded(response: Response) -> Arc<Proposal> {
    let proposal = protocol::fixtures::proposal("p");
    Arc::new(Proposal { current: ProposalRevision { response: Some(response), ..proposal.current }, ..proposal })
}

pub(super) fn answered() -> Arc<Proposal> {
    responded(Response::Chose(Choice { chosen: vec![OptionPlace(1)], note: String::new(), at_ms: 0 }))
}
