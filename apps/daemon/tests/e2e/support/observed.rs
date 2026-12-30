use client_core::Connection;
use protocol::capability::setup::ToolServerState;
use protocol::client::reader::ItemId;
use protocol::client::window::{Filter, Window};
use protocol::event::ChatEvent;
use protocol::model::{Branches, ChatId, Observation, Observed, Seq, WorkspaceId};

pub(crate) fn hub_servers(client: &Connection, chat: &ChatId) -> Vec<ToolServerState> {
    let listed = super::related_records(client, chat).observations.into_iter().map(Observation::from);
    let servers = listed.filter_map(|observation| match observation {
        Observation::ChatToolServers { servers: Observed::AsOf { value, .. }, .. } => Some(value),
        _ => None,
    });
    servers.flatten().filter(|server| server.hubs.is_some()).collect()
}

pub(crate) fn known<T>(observed: &Observed<T>) -> Option<&T> {
    match observed {
        Observed::Current { value } | Observed::AsOf { value, .. } => Some(value),
        Observed::NotKnown | Observed::Unknown => None,
    }
}

pub(crate) fn branches_once(
    client: &Connection,
    id: &WorkspaceId,
    what: &str,
    holds: impl Fn(Option<&Branches>) -> bool,
) -> Option<Branches> {
    let feed = client_core::RecordsFeed::start(client);
    let _watching = feed.follow_workspace(id);
    let mut branches = None;
    super::wait_until(what, || {
        let snapshot = feed.snapshot();
        let Some(detail) = snapshot.workspace_detail(id) else { return false };
        branches = known(&detail.branches).cloned();
        holds(branches.as_ref())
    });
    branches
}

pub(crate) fn at_the_hub<T>(client: &Connection, pick: impl Fn(&Observation) -> Option<T>) -> Option<T> {
    client.records().unwrap().observations.iter().find_map(pick)
}

pub(crate) fn writing(open: &client_core::TranscriptReader) -> String {
    open.read(|log| log.tail().messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect())
}

pub(crate) fn reply_at(daemon: &super::TestDaemon, chat: &ChatId, seq: Seq) -> ChatEvent {
    let hub = daemon.hub();
    let open = hub.hub().open_transcript(chat, client_core::View::Own);
    let item = ItemId { seq, member: 0 };
    let window = Window::Around { item, before: 0, after: 0, filter: Filter::Conversation };
    open.move_window(window);
    super::wait_until("the reply alone", || open.read(|log| log.complete() && log.window() == Some(window)));
    let page = open.version();
    let [item] = page.loaded_items() else { panic!("only the reply") };
    assert_eq!(item.order.id.seq, seq);
    item.event(&open.document())
}
