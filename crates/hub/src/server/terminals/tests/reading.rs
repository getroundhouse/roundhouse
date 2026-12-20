use std::time::Duration;

use protocol::client::v7::ClientToHub;
use protocol::model::Rev;
use protocol::terminal::reads::{ReadFailure, Terminals};
use protocol::terminal::{Numbering, RowNumber, TerminalPoint, TerminalRange, TerminalText, TerminalTextReply};
use protocol::worker::{WorkerRequest, WorkerResponse};
use rrpc::{Context, Error};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::hub::tests::{hub_with_worktree, serving, terminal_in_w};
use crate::server::tests::revocable_service;
use crate::worker_link::WorkerLink;

#[tokio::test(start_paused = true)]
async fn checking_the_worker_keeps_the_copy_on_its_record_and_within_the_callers_budget() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (sent, mut checks) = mpsc::unbounded_channel();
    let link = WorkerLink::answering(move |request| {
        if let WorkerRequest::TerminalRows(check) = request {
            sent.send(check).unwrap();
            return None;
        }
        if let WorkerRequest::TerminalText(asked) = request {
            return Some(Ok(WorkerResponse::TerminalText(TerminalTextReply {
                numbering: asked.numbering,
                text: "last".into(),
                rest: None,
                joins: false,
            })));
        }
        Some(Ok(crate::hub::tests::taken(&request)))
    });
    serving(&hub, &link);
    let previous = hub.terminal_open(terminal_in_w("t")).await.unwrap();
    hub.terminal_ended(&previous.id, link.id).await;
    let shell = hub.terminal_open(terminal_in_w("t")).await.unwrap();
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub, &client);
    let from = TerminalPoint { row: RowNumber::new(21), col: 3 };
    let range = TerminalRange { from, to: TerminalPoint { col: 7, ..from } };
    let numbering = Numbering::new(2);
    let request = TerminalText { id: shell.id, numbering, range, rectangle: true };
    let budget = Duration::from_millis(100);
    let read = async |record: Rev| {
        let method = ClientToHub::spec().method("Terminals.text").unwrap();

        let cx = Context::incoming(method, (Instant::now() + budget).into_std(), None, false)?;
        service.text(cx, request.clone(), Some(record)).await?.into_reply()
    };
    assert_ne!(previous.rev, shell.rev);
    assert_eq!(read(previous.rev).await, Ok(Err(ReadFailure::SelectionLost)));
    assert!(checks.try_recv().is_err());
    let began = Instant::now();
    assert_eq!(read(shell.rev).await, Err(Error::Timeout));
    assert!(began.elapsed() < budget * 2);
    let check = checks.try_recv().unwrap();
    assert_eq!(
        (check.terminal, check.numbering, check.from, check.count),
        (request.id.clone(), numbering, from.row, 0)
    );
}
