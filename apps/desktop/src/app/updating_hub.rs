use gpui_kit::Context;
use protocol::client::admin::HubUpdateTo;
use protocol::model::Rev;

use super::{AppView, Updating};

/// Only this client made it, so the app keeps it. How an update the hub took goes is the hub's record. A new
/// connection forgets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HubUpdateAsk {
    /// When its record was at `rev`. The card says it's updating, so it isn't asked twice, until the hub says the
    /// update failed after that.
    Asked { next: String, rev: Rev },
    /// The card says `why` until it's asked again.
    Refused { next: String, why: String },
}

impl AppView {
    /// Asks the hub to update to the next version. Once it has started, its record says it's updating, which the card
    /// follows. Why it refused, if it does, goes on the card.
    pub fn update_hub(&mut self, cx: &mut Context<Self>) {
        let Some(Updating::Hub { next, updating: false, .. }) = self.build_line(cx).update else { return };
        if !self.is_connected() {
            return;
        }
        let rev = self.records.hub_update().map_or(Rev::default(), |found| found.rev);
        self.hub_update_asked = Some(HubUpdateAsk::Asked { next: next.clone(), rev });
        cx.notify();
        let asking = self.linked.ask(HubUpdateTo { version: next.clone() });
        cx.spawn(async move |this, cx| {
            let asked = asking.recv().await;
            let Err(e) = asked else { return };
            let why = client_core::refusals::reason(&e);
            let _ = this.update(cx, |this, cx| {
                this.hub_update_asked = Some(HubUpdateAsk::Refused { next, why });
                cx.notify();
            });
        })
        .detach();
    }
}
