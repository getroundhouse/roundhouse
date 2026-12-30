//! The agent says which tools it can use. Its worker can fill in definitions for those names and artwork
//! from the servers' replies this run.

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use agents::AgentOutput;
use protocol::capability::Report;
use protocol::capability::setup::{ServerIcon, ServerState, ServerTool, ToolServerState};
use tokio::sync::mpsc;
use worker_execution::{Enrich, Enriched};

use super::server_icons::Icons;
use crate::linked_images::{keep_in, may_link_images};
use crate::tools::{Given, Listing, Source};

/// What one run's output gains before the hub has it: the images its text points to, and what its tool servers said of
/// themselves.
pub(super) struct Details {
    pub(super) worktree: PathBuf,
    pub(super) reports: ToolReports,
}

impl Enrich for Details {
    fn enrich(&mut self, said: AgentOutput) -> Enriched {
        match said {
            AgentOutput::Event { body, timing, raw, mut attachments } if may_link_images(&body) => {
                let worktree = self.worktree.clone();
                Enriched::Reading(Box::pin(async move {
                    let (body, linked) = keep_in(&worktree, body).await;
                    attachments.extend(linked);
                    AgentOutput::Event { body, timing, raw, attachments }
                }))
            }
            AgentOutput::Event { .. }
            | AgentOutput::Delta(_)
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Execution(_)
            | AgentOutput::Exited { .. } => Enriched::Ready(self.reports.said(said)),
        }
    }

    fn more(&mut self) -> Pin<Box<dyn Future<Output = AgentOutput> + Send + '_>> {
        Box::pin(self.reports.more())
    }
}

pub(super) struct ToolReports {
    given: Given,
    listings: mpsc::Receiver<Listing>,
    offered: HashMap<Source, Offered>,
    images: Icons,
    reported: Vec<ToolServerState>,
    sent: Vec<ToolServerState>,
}

#[derive(Default)]
struct Offered {
    icons: Arc<[ServerIcon]>,
    tools: Arc<[ServerTool]>,
    next: Option<String>,
}

impl ToolReports {
    pub(super) fn new(given: Given, listings: mpsc::Receiver<Listing>) -> Self {
        Self {
            given,
            listings,
            offered: HashMap::new(),
            images: Icons::default(),
            reported: Vec::new(),
            sent: Vec::new(),
        }
    }

    /// Tool lists can arrive before or after the CLI reports its servers. Only the server report answers a reload.
    fn said(&mut self, said: AgentOutput) -> AgentOutput {
        let (servers, report): (_, fn(Vec<ToolServerState>) -> Report) = match said {
            AgentOutput::Report(Report::ToolServers { servers }) => {
                (servers, |servers| Report::ToolServers { servers })
            }
            AgentOutput::Report(Report::ToolServerDetails { servers }) => {
                (servers, |servers| Report::ToolServerDetails { servers })
            }
            AgentOutput::Exited { .. } => {
                self.reported.clear();
                self.sent.clear();
                return said;
            }
            AgentOutput::Event { .. }
            | AgentOutput::Delta(_)
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Execution(_) => return said,
        };
        self.reported = match &*self.given.lock() {
            Some(tools) => tools.with_sources(servers),
            None => servers,
        };
        self.pending();
        self.sent = self.details();
        AgentOutput::Report(report(self.sent.clone()))
    }

    /// What a listing or an icon that has just arrived adds. Everything it learns stays in `self` if it's dropped.
    async fn more(&mut self) -> AgentOutput {
        loop {
            tokio::select! {
                Some(listing) = self.listings.recv() => self.observe(listing),
                Some(()) = self.images.received() => {}
                else => return std::future::pending().await,
            }
            self.pending();
            let servers = self.details();
            if servers != self.sent {
                self.sent.clone_from(&servers);
                return AgentOutput::Report(Report::ToolServerDetails { servers });
            }
        }
    }

    /// Coalesce the listings that have already arrived without waiting on another.
    fn pending(&mut self) {
        for _ in 0..self.listings.len() {
            if let Ok(listing) = self.listings.try_recv() {
                self.observe(listing);
            }
        }
    }

    fn observe(&mut self, listing: Listing) {
        match listing {
            Listing::Icons { id, icons } => self.offered.entry(Source::Saved(id)).or_default().icons = icons,
            Listing::Tools { source, tools, cursor, next } => {
                self.offered.entry(source).or_default().add(tools, cursor.as_deref(), next);
            }
        }
    }

    fn details(&mut self) -> Vec<ToolServerState> {
        let mut servers = self.reported.clone();
        for server in &mut servers {
            let source = server
                .hubs
                .clone()
                .map(Source::Saved)
                .or_else(|| server.built_in.map(|_| Source::BuiltIn(server.name.clone())));
            if let Some(offered) = source.and_then(|source| self.offered.get(&source)) {
                if !offered.icons.is_empty() {
                    server.icons = offered.icons.clone();
                }
                if server.state == ServerState::Connected
                    && !server.catalog.is_empty()
                    && offered.next.is_none()
                    && !offered.tools.is_empty()
                {
                    offered.describe(server);
                }
            }
            self.images.inline(&mut server.icons);
        }
        ToolServerState::bound_reports(&mut servers);
        servers
    }
}

impl Offered {
    /// Never show part of a paginated list, or append a page to a different request.
    fn add(&mut self, tools: Arc<[ServerTool]>, cursor: Option<&str>, next: Option<String>) {
        if cursor.is_none() {
            self.tools = tools;
        } else if cursor == self.next.as_deref() && !self.tools.is_empty() && !tools.is_empty() {
            self.tools = ServerTool::collect(self.tools.iter().chain(tools.iter()).cloned().map(Some));
        } else {
            return;
        }
        self.next = next;
    }

    fn describe(&self, server: &mut ToolServerState) {
        // A reconnect can succeed even if listing tools failed. Only the CLI can confirm the current names.
        let fill = |mut tool: ServerTool| {
            if let Ok(index) = self.tools.binary_search_by(|offered| offered.name.cmp(&tool.name)) {
                let offered = &self.tools[index];
                if tool.description.is_none() {
                    tool.description.clone_from(&offered.description);
                }
                if tool.inputs.is_empty() {
                    tool.inputs.clone_from(&offered.inputs);
                }
            }
            Some(tool)
        };
        server.catalog = ServerTool::collect(server.catalog.iter().cloned().map(fill));
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::setup::BuiltInServer;
    use serde_json::json;

    use super::*;

    fn reports() -> ToolReports {
        ToolReports::new(Given::default(), mpsc::channel(1).1)
    }

    #[test]
    fn names_from_the_cli_limit_the_list_even_when_a_builtin_listed_more() {
        let mut reports = reports();
        let mut server = ToolServerState::new("browser".into(), ServerState::Connected);
        server.tools = Some(1);
        server.catalog = Arc::new([ServerTool::named("navigate").unwrap()]);
        reports.reported.push(server.clone());
        server.built_in = Some(BuiltInServer::Browser);
        reports.reported.push(server);
        let tools =
            ServerTool::catalog(&[json!({"name": "navigate", "description": "Open a URL."}), json!({"name": "close"})]);
        let source = Source::BuiltIn("browser".into());
        reports.observe(Listing::Tools { source, tools, cursor: None, next: None });

        let details = reports.details();

        assert!(details[0].catalog[0].description.is_none(), "the CLI's own server");
        assert_eq!(details[1].catalog.len(), 1);
        assert_eq!(details[1].catalog[0].description.as_deref(), Some("Open a URL."));
    }

    #[test]
    fn only_matching_pages_together_describe_the_tools_the_cli_saw() {
        let mut reports = reports();
        let mut server = ToolServerState::new("tickets".into(), ServerState::Connected);
        server.hubs = Some("t".into());
        server.tools = Some(2);
        server.catalog = ServerTool::collect(["edit", "lookup"].into_iter().map(ServerTool::named));
        reports.reported.push(server);
        let page = |name, cursor, next| Listing::Tools {
            source: Source::Saved("t".into()),
            tools: ServerTool::catalog(&[json!({"name": name, "description": "Find an issue."})]),
            cursor,
            next,
        };

        reports.observe(page("lookup", None, Some("next".into())));
        assert!(reports.details()[0].catalog[1].description.is_none());
        reports.observe(page("remove", Some("wrong".into()), None));
        assert!(reports.details()[0].catalog[1].description.is_none());
        reports.observe(page("edit", Some("next".into()), None));

        let details = reports.details();
        assert_eq!(details[0].tools, Some(2));
        let names = details[0].catalog.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names, ["edit", "lookup"]);
        assert!(details[0].catalog.iter().all(|tool| tool.description.is_some()));
    }

    #[test]
    fn a_successful_reconnect_with_a_failed_listing_does_not_restore_the_previous_tools() {
        let mut reports = reports();
        let mut server = ToolServerState::new("tickets".into(), ServerState::Connected);
        server.hubs = Some("t".into());
        server.tools = Some(1);
        server.catalog = Arc::new([ServerTool::named("lookup").unwrap()]);
        reports.reported.push(server);
        reports.observe(Listing::Tools {
            source: Source::Saved("t".into()),
            tools: ServerTool::catalog(&[json!({"name":"lookup","description":"Find an issue."})]),
            cursor: None,
            next: None,
        });
        assert!(reports.details()[0].catalog[0].description.is_some());

        let server = &mut reports.reported[0];
        server.state = ServerState::Starting;
        server.tools = None;
        server.catalog = Arc::default();
        assert!(reports.details()[0].catalog.is_empty());
        reports.reported[0].state = ServerState::Connected;

        let details = reports.details();
        assert_eq!(details[0].tools, None);
        assert!(details[0].catalog.is_empty());
        reports.reported[0].tools = Some(1);
        assert!(reports.details()[0].catalog.is_empty(), "a count alone gives no names");
    }

    #[tokio::test]
    async fn even_without_the_workers_servers_only_inline_icons_leave_the_worker() {
        let mut reports = reports();
        let mut server = ToolServerState::new("any".into(), ServerState::Connected);
        let origin = "https://127.0.0.1";
        let inline = "data:image/png;base64,YQ==";
        let sources = [json!({"src": format!("{origin}/logo")}), json!({"src":inline})];
        server.icons = ServerIcon::at_origin(&sources, origin);
        assert_eq!(server.icons.len(), 2);
        let report = AgentOutput::Report(Report::ToolServers { servers: vec![server.clone()] });

        let AgentOutput::Report(Report::ToolServers { servers }) = reports.said(report) else { panic!() };

        assert_eq!(servers[0].icons.len(), 1);
        assert_eq!(servers[0].icons[0].src, inline);
        assert!(reports.images.received().await.is_none(), "no download from a private address");

        server.tools = Some(1);
        server.catalog = Arc::new([ServerTool::named("find").unwrap()]);
        let details = AgentOutput::Report(Report::ToolServerDetails { servers: vec![server] });
        let AgentOutput::Report(Report::ToolServerDetails { servers }) = reports.said(details) else {
            panic!("expected a details update")
        };
        assert_eq!(servers[0].icons.len(), 1);
        assert_eq!(servers[0].icons[0].src, inline);
        assert_eq!(servers[0].catalog[0].name, "find");
    }
}
