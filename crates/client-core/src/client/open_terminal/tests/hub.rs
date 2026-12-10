use std::path::Path;

use protocol::client::subscriptions::{Follow, Subscribed};
use protocol::client::{ClientRequest, ClientResponse, ErrorCode, HubFrame, ReplyOutcome};
use protocol::terminal::{TerminalExit, TerminalPicture, TerminalSize, TerminalUpdate};
use terminal_state::Mirror;

use super::following::{SIZE, pictures_at};
use crate::stand_in_hub::{Does, listen, refusing_every_start, subscribed};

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
    let watch = subscribe.start.iter().find(|start| matches!(start.follow, Follow::Terminal { .. }))?;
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

/// Serves a static terminal mirror over a stand-in hub, answering `Subscribe(Follow::Terminal)`, `TerminalRows`,
/// `TerminalBounds`, and `TerminalText`.
pub(super) fn serve_mirror(socket: &Path, bytes: Vec<u8>) {
    let initial = pictures_at(SIZE, &[&bytes]);
    let mirror = move || {
        let mut m = Mirror::new(SIZE).unwrap();
        m.write(&bytes);
        m
    };
    listen(socket, move |request| {
        if let ClientRequest::Subscribe(sub) = &request {
            return subscribed(sub, |subscription_id, follow| {
                if !matches!(follow, Follow::Terminal { .. }) {
                    return Vec::new();
                }
                initial.iter().cloned().map(|picture| HubFrame::TerminalPicture { subscription_id, picture }).collect()
            });
        }
        let response = if let ClientRequest::TerminalRows(req) = &request {
            ClientResponse::TerminalRows(mirror().history_rows(req.numbering, req.from, req.count).unwrap())
        } else if let ClientRequest::TerminalBounds(req) = &request {
            ClientResponse::TerminalBounds(mirror().bounds(req.numbering, req.at, req.of).unwrap())
        } else if let ClientRequest::TerminalText(req) = &request {
            ClientResponse::TerminalText(mirror().text(req.numbering, req.range, req.rectangle).unwrap())
        } else {
            ClientResponse::Ok
        };
        Does::Answers(Box::new(ReplyOutcome::Response(response)))
    });
}
