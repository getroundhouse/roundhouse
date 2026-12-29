use protocol::model::{ToolServerName, ToolServerUrl};

#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    pub name: &'static str,
    pub url: &'static str,
    pub description: &'static str,
}

pub const ANALYSIS: Service =
    Service { name: "Artificial Analysis", url: "https://mcp.artificialanalysis.ai/mcp", description: "AI benchmarks" };

pub const DRIVE: Service =
    Service { name: "Google Drive", url: "https://drivemcp.googleapis.com/mcp/v1", description: "Files and folders" };

const SERVICES: &[Service] = &[
    ANALYSIS,
    Service { name: "Figma", url: "https://mcp.figma.com/mcp", description: "Designs and components" },
    Service { name: "GitHub", url: "https://api.githubcopilot.com/mcp/", description: "Code and pull requests" },
    Service { name: "Gmail", url: "https://gmailmcp.googleapis.com/mcp/v1", description: "Messages and drafts" },
    Service {
        name: "Google Calendar",
        url: "https://calendarmcp.googleapis.com/mcp/v1",
        description: "Calendars and events",
    },
    Service { name: "Google Docs", url: "https://docsmcp.googleapis.com/mcp/v1", description: "Documents" },
    DRIVE,
    Service { name: "Google Sheets", url: "https://sheetsmcp.googleapis.com/mcp/v1", description: "Spreadsheets" },
    Service { name: "Linear", url: "https://mcp.linear.app/mcp", description: "Issues and projects" },
    Service { name: "Notion", url: "https://mcp.notion.com/mcp", description: "Pages and databases" },
    Service { name: "Sentry", url: "https://mcp.sentry.dev/mcp", description: "Errors and performance" },
    Service { name: "Slack", url: "https://mcp.slack.com/mcp", description: "Channels and messages" },
];

impl Service {
    fn matches(&self, query: &str) -> bool {
        let host = self.url.trim_start_matches("https://").split('/').next().unwrap_or_default();
        self.name.to_ascii_lowercase().contains(query) || host.contains(query)
    }

    pub fn project_name(&self) -> &'static str {
        self.name.strip_prefix("Google ").unwrap_or(self.name)
    }

    /// Only for the initial value. A later conflict leaves the person's entry in place.
    pub fn suggested_name<'a>(&self, names: impl Iterator<Item = &'a ToolServerName>) -> String {
        let names: Vec<_> = names.collect();
        let default = self.project_name();
        // One more candidate than servers is enough. If a future catalog name loses its number
        // when shortened for agents, let the form explain the conflict.
        std::iter::once(default.to_owned())
            .chain((2..=names.len() + 1).map(|number| format!("{default} {number}")))
            .find(|name| {
                ToolServerName::typed(name)
                    .is_ok_and(|candidate| !names.iter().any(|used| candidate.is_same_for_agents(used)))
            })
            .unwrap_or_else(|| default.to_owned())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Search {
    Results(Vec<&'static Service>),
    Exact(&'static Service),
    Invalid,
    Custom,
}

pub fn search(text: &str) -> Search {
    if !text.contains("://") {
        let query = text.trim().to_ascii_lowercase();
        let found: Vec<_> = SERVICES.iter().filter(|service| service.matches(&query)).collect();
        if found.is_empty() && query.contains(['.', '/']) {
            return Search::Invalid;
        }
        return Search::Results(found);
    }
    let Ok(url) = ToolServerUrl::typed(text) else { return Search::Invalid };
    SERVICES.iter().find(|service| service.url == url.as_str()).map_or(Search::Custom, Search::Exact)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_account_gets_the_first_free_name_as_agents_see_it() {
        let names = ["Drive 4", "drive", "DRIVE__2"].map(|name| ToolServerName::typed(name).unwrap());
        assert_eq!(DRIVE.suggested_name(names[..1].iter()), "Drive");
        assert_eq!(DRIVE.suggested_name(names[..2].iter()), "Drive 2");
        assert_eq!(DRIVE.suggested_name(names.iter()), "Drive 3");

        for service in SERVICES {
            let first = ToolServerName::typed(service.project_name()).unwrap();
            let next = service.suggested_name([&first].into_iter());
            assert_eq!(next, format!("{} 2", service.project_name()));
            assert!(!first.is_same_for_agents(&ToolServerName::typed(&next).unwrap()));
        }
    }

    #[test]
    fn search_by_name_or_host_but_match_an_address_only_in_full() {
        for service in SERVICES {
            assert_eq!(search(service.url), Search::Exact(service));
            assert_eq!(search(&format!("{}?account=work", service.url)), Search::Custom);
        }
        assert_eq!(search(" dRiVe "), Search::Results(vec![&DRIVE]));
        assert_eq!(search("drivemcp.googleapis.com"), Search::Results(vec![&DRIVE]));
        assert_eq!(search("mcp.linear.app/mcp"), Search::Invalid);
        assert_eq!(search("private.example.com"), Search::Invalid);
        assert_eq!(search("https://api.githubcopilot.com/mcp/readonly"), Search::Custom);
        assert_eq!(search("https://"), Search::Invalid);
        assert_eq!(search("https://user:secret@example.org"), Search::Invalid);
        assert_eq!(search("runbooks"), Search::Results(Vec::new()));
    }
}
