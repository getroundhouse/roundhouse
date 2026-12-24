use protocol::client::sidebar::{Edit, EditOutcome, Sections, Sidebar};
use rrpc::{Context, Error, Feed, HandlerResult, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::Hub;
use crate::store::Scan;

impl Sidebar for Service {
    async fn current(&self, cx: Context) -> Result<Feed<Sections, Sections>> {
        self.list(cx, self.hub.sidebar_changes()).await
    }

    async fn edit(&self, cx: Context, edit: Edit) -> HandlerResult<EditOutcome> {
        let outcome = self
            .hub
            .edit_sidebar(edit, self.access.clone(), cx.deadline())
            .await
            .map_err(|e| failure(e.code))?
            .ok_or(Error::Timeout)?;
        cx.reply(outcome)
    }
}

impl List for Sections {
    type Change = Self;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        let list = hub.blocking(move |store| store.sidebar(Some(&scan))).await.map_err(|e| failure(e.code))?;
        Ok((list, None))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        (self.sections != next.sections || self.pinned != next.pinned).then(|| next.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::client::sidebar::{Icon, SidebarClient};
    use protocol::client::v7::ClientToHub;
    use protocol::model::WorkspaceId;
    use rrpc::Update;
    use waiting::task::for_signal;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    #[tokio::test]
    async fn sidebar_edits_reach_another_device_in_order_even_if_the_first_reply_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = |device| SidebarClient::new(hub.seven_for_test(device, tokio::runtime::Handle::current()));
        let phone_client = client("phone");
        let mut phone = phone_client.current().watch().await.unwrap();
        assert!(phone.initial.sections.is_empty());
        assert!(ClientToHub::spec().method("Sidebar.edit").unwrap().ordered);
        let desktop = client("desktop");
        let result = desktop.edit(Edit::Create { name: "Routes".into(), icon: Some(Icon::Route) }).await.unwrap();
        let EditOutcome::Created { id } = result else { panic!() };
        let Update::Value(created) = for_signal("section created", phone.next()).await.unwrap() else { panic!() };
        assert_eq!(created.sections[0].id, id);
        assert_eq!(created.sections[0].icon, Some(Icon::Route));

        let rename = |name: &str| desktop.edit(Edit::Rename { id: id.clone(), name: name.into(), icon: None });
        drop(rename("Station").enqueue().unwrap());
        assert_eq!(rename("Map").await.unwrap(), EditOutcome::Applied);
        drop(desktop.edit(Edit::Move { workspace: "w".into(), section: Some(id) }).enqueue().unwrap());
        assert_eq!(
            desktop.edit(Edit::Pin { workspace: "w".into(), pinned: true }).await.unwrap(),
            EditOutcome::Applied
        );
        let pinned = for_signal("workspace pinned", async {
            loop {
                if let Update::Value(value) = phone.next().await.unwrap()
                    && !value.pinned.is_empty()
                {
                    break value;
                }
            }
        })
        .await;
        assert_eq!(pinned.pinned, [WorkspaceId::from("w")]);
        assert_eq!(pinned.sections[0].name, "Map");
        assert_eq!(pinned.sections[0].workspaces, pinned.pinned);
        assert!(pinned.through > created.through);
        assert_eq!(client("reconnected").current().watch().await.unwrap().initial, pinned);
    }

    #[tokio::test]
    async fn a_queued_sidebar_edit_cannot_outlive_its_deadline_or_device_registration() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let (service, registered) = revocable_service(hub.clone(), &hub.updates.clients.connection());
        let method = ClientToHub::spec().method("Sidebar.edit").unwrap();
        let edit = |deadline| {
            let cx = Context::incoming(method, deadline, None, false).unwrap();
            service.edit(cx, Edit::Create { name: "Map".into(), icon: None })
        };
        assert_eq!(edit(Instant::now()).await.err(), Some(Error::Timeout));
        let mut queued = std::pin::pin!(edit(Instant::now() + WAIT));
        {
            let _writer = hub.store().holding_writes();
            assert!(queued.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
            registered.send_replace(true);
        }
        assert_eq!(for_signal("revoked edit", queued).await.err(), Some(Error::Unauthorized));
        assert!(hub.store().sidebar(None).unwrap().sections.is_empty());
    }
}
