use std::time::Instant;

use protocol::client::ClientRequest;
use protocol::client::projects::{RPC_TIMEOUT, Rename};
use protocol::client::v7::ClientToHub;
use rrpc::Error;

use super::ProjectLink;
use crate::stand_in_hub::{self, Does};

struct TimedOut(flume::Sender<rrpc::Request>);

impl rrpc::Link for TimedOut {
    fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Projects.rename");
        let deadline = request.deadline.unwrap();
        assert!(deadline <= Instant::now() + RPC_TIMEOUT);
        self.0.send(request).unwrap();
        Ok(rrpc::Pending::new(deadline, Box::pin(async { Err(Error::Timeout) })))
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        panic!("unexpected subscription")
    }
}

fn timed_out(calls: flume::Sender<rrpc::Request>, hub: &str, caller: &str) -> ProjectLink {
    ProjectLink::on(hub.into(), caller.into(), ClientToHub::client(TimedOut(calls)), |_| {
        panic!("a rename must not use the subscription scheduler")
    })
}

#[test]
fn a_timeout_ends_the_attempt() {
    let (calls, admitted) = flume::unbounded();
    let (client, heard) = stand_in_hub::pipe(|_| Does::HangsUp);
    assert!(client.inner.projects.set(timed_out(calls.clone(), "hub", "cli")).is_ok());
    let request = Rename { project: "a".into(), name: " Alpha ".into() };
    let stats = client.inner.lasting.lock().recorder.watch();
    let result = client.save_project_name(request.project.clone(), request.name.clone());
    assert!(matches!(result, Err(crate::ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));
    let save = admitted.try_recv().unwrap();
    assert_eq!(save.input, rrpc::encode((&request,)).unwrap());
    assert!(admitted.is_empty());
    assert_eq!(stats.pending().count, 0);
    let completed = stats.completed();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].name, "Rename");
    assert!(completed[0].timeout && !completed[0].retry);
    assert!(heard.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));
}
