use std::sync::Arc;

use protocol::client::v7::ClientToHub;
use rrpc::{Client, Delivery, Generation, Incoming, Link, Opening, Pending, Request, Task};

use super::{HeldList, WireRules};

impl WireRules {
    pub(crate) fn client(&self, client: Client) -> Client {
        ClientToHub::client(Gated { client, gate: self.held_workspaces.clone() })
    }
}

struct Gated {
    client: Client,
    gate: HeldList,
}

impl Link for Gated {
    fn enqueue(&self, request: Request) -> rrpc::Result<Pending<Vec<u8>>> {
        self.client.enqueue(request)
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        if request.method.name != "Workspaces.list" || !request.watching {
            return self.client.exchange(request);
        }
        Box::pin(async move {
            let mut opening = self.client.exchange(request).await?;
            if let Opening::Accepted { next, .. } = &mut opening {
                if let Some(ticket) = self.gate.ticket() {
                    ticket.wait().await;
                }
                if let Some(stream) = next.take() {
                    *next = Some(Box::new(Updates { stream, gate: self.gate.clone() }));
                }
            }
            Ok(opening)
        })
    }
}

struct Updates {
    stream: Box<dyn Incoming>,
    gate: HeldList,
}

impl Incoming for Updates {
    fn generation(&self) -> rrpc::Result<Arc<dyn Generation>> {
        self.stream.generation()
    }

    fn restarted(&self) -> bool {
        self.stream.restarted()
    }

    fn ready(&self) -> bool {
        self.stream.ready()
    }

    fn caught_up(&self) -> bool {
        self.stream.caught_up()
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async move {
            let delivery = self.stream.next().await?;
            if let Some(ticket) = self.gate.ticket() {
                ticket.wait().await;
            }
            Ok(delivery)
        })
    }
}
