use std::path::Path;

use protocol::client::subscriptions::{Subject, Subscribed};
use protocol::client::v7::ClientToHub;
use protocol::client::{ClientRequest, ClientResponse, ErrorCode, HubFrame, ReplyOutcome};
use protocol::model::{Rev, Terminal};
use protocol::terminal::{TerminalExit, TerminalPicture, TerminalSize, TerminalUpdate};

use super::following::{SIZE, pictures_at};
use crate::stand_in_hub::{Does, listen, pipe, refusing_every_start, subscribed};

/// Lets a close through even while the watch is held. Never answers typing or resizing.
pub(super) fn holding_watch(held: flume::Receiver<()>) -> (crate::Connection, flume::Receiver<ClientRequest>) {
    pipe(move |request| {
        if let ClientRequest::TerminalClose(close) = request {
            let terminal = Terminal { id: close.id, workspace_id: "w".into(), opened_at_ms: 1, rev: Rev::new(1) };
            return Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Terminal(terminal))));
        }
        let ClientRequest::Subscribe(subscribe) = &request else { return Does::Nothing };
        if !watches(&request) {
            return subscribed(subscribe, |_, _| Vec::new());
        }
        let screen = subscribed(subscribe, |subscription_id, _| {
            let picture = showing(&[b"$ "]).pictures.remove(0);
            vec![HubFrame::TerminalPicture { subscription_id, picture }]
        });
        Does::After(held.clone(), Box::new(screen))
    })
}

pub(super) struct Watched {
    pub(super) pictures: Vec<TerminalPicture>,
    pub(super) exited: bool,
}

/// Answers each watch with what `watched_for` gives for how many watches there have been, or with no such terminal for
/// `None`. It goes away once it's sent what's typed, if `hangs_up_on_typing`.
pub(super) fn start_hub(
    socket: &Path,
    hangs_up_on_typing: bool,
    watched_for: impl Fn(usize) -> Option<Watched> + Send + 'static,
) -> flume::Receiver<ClientRequest> {
    let (asked, told) = flume::unbounded();
    let mut watched_count = 0;
    let ok = || Box::new(ReplyOutcome::Response(ClientResponse::Ok));
    listen(socket, move |request| {
        let Some(subscription_id) = watch_of(&request) else {
            let hangs_up = hangs_up_on_typing && matches!(request, ClientRequest::TerminalTyped(_));
            let answer = if let ClientRequest::Subscribe(subscribe) = &request {
                subscribed(subscribe, |_, _| Vec::new())
            } else {
                Does::Answers(ok())
            };
            let _ = asked.send(request);
            return if hangs_up { Does::HangsUp } else { answer };
        };
        watched_count += 1;
        let Some(watched) = watched_for(watched_count) else {
            let _ = asked.send(request.clone());
            return Does::Answers(Box::new(refusing_every_start(&request, ErrorCode::NotFound, "no such terminal")));
        };
        let mut sent: Vec<HubFrame> = watched
            .pictures
            .into_iter()
            .map(|picture| HubFrame::TerminalPicture { subscription_id, picture })
            .collect();
        if watched.exited {
            let update = TerminalUpdate::Exited(TerminalExit { code: Some(0) });
            sent.push(HubFrame::Terminal { subscription_id, update });
        }
        let started = ClientResponse::Subscribed(Subscribed::default());
        let _ = asked.send(request);
        Does::AnswersThen(Box::new(ReplyOutcome::Response(started)), sent)
    });
    told
}

pub(super) fn watch_of(request: &ClientRequest) -> Option<u64> {
    let ClientRequest::Subscribe(subscribe) = request else { return None };
    let watch = subscribe.start.iter().find(|start| matches!(start.subject, Subject::Terminal { .. }))?;
    Some(watch.subscription_id)
}

pub(super) fn watches(request: &ClientRequest) -> bool {
    watch_of(request).is_some()
}

pub(super) fn showing(writes: &[&[u8]]) -> Watched {
    showing_at(SIZE, writes)
}

pub(super) fn showing_at(size: TerminalSize, writes: &[&[u8]]) -> Watched {
    Watched { pictures: pictures_at(size, writes), exited: false }
}

pub(super) struct HoldRows {
    pub(super) asked: flume::Sender<()>,
    pub(super) release: flume::Receiver<()>,
}

impl HoldRows {
    pub(super) fn on(self, client: &crate::Connection) {
        client.use_client_seven(ClientToHub::client(self), |_| panic!("unexpected subscription")).unwrap();
    }
}

impl rrpc::Link for HoldRows {
    fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Terminals.rows");
        self.asked.send(()).unwrap();
        self.release.recv().unwrap();
        Err(rrpc::Error::Disconnected)
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        panic!("unexpected subscription")
    }
}
