use client_core::mcp_oauth::{GOOGLE, SLACK};
use gpui_kit::ParentElement as _;
use look::on_boards::Undecided;
use protocol::client::mcp_oauth::Saved;

use super::examples::client;
use super::matching::{ClientExample, google, slack};
use super::view::{Sample, Show};
use crate::mcp_oauth::Screen;

#[derive(Clone, Copy)]
pub enum DirectoryCase {
    One,
    Paths,
    Busy,
}

#[derive(Clone, Copy)]
pub enum DirectoryView {
    Providers,
    Hover(usize),
    Clients(usize),
}

struct Group {
    issuer: &'static str,
    clients: Vec<Saved>,
}

impl DirectoryCase {
    fn groups(self) -> Vec<Group> {
        let google = Group { issuer: GOOGLE, clients: google() };
        let slack = Group { issuer: SLACK, clients: slack() };
        match self {
            Self::One => vec![Group { issuer: GOOGLE, clients: vec![ClientExample::Archive.registration()] }],
            Self::Paths => [
                "https://login.example.org/organizations/engineering/platform/production",
                "https://login.example.org/organizations/engineering/platform/preview",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, issuer)| Group {
                issuer,
                clients: vec![client(issuer, "Reports", &format!("reports-{i}"), &["Reports"])],
            })
            .collect(),
            Self::Busy => {
                let group = |issuer, prefix, names: &[&str]| {
                    let clients = names
                        .iter()
                        .enumerate()
                        .map(|(i, name)| {
                            let id = format!("{prefix}-{:04}", 1437 + 29 * i);
                            client(issuer, name, &id, &["Reports"])
                        })
                        .collect();
                    Group { issuer, clients }
                };
                vec![
                    google,
                    group("https://login.example.org/ops", "ops", &["Build logs", "Planning", "Reports", "Support"]),
                    group(
                        "https://login.example.org/research",
                        "lab",
                        &["Analysis", "Metrics", "Reports", "Trends", "Warehouse"],
                    ),
                    group(
                        "https://mcp.notion.com",
                        "notes",
                        &["Company wiki", "Engineering", "Help centre", "Projects", "Research", "Support"],
                    ),
                    slack,
                ]
            }
        }
    }
}

pub fn directory(case: DirectoryCase, view: DirectoryView, show: Show) -> Undecided {
    Undecided::new(move |window, cx| {
        let groups = case.groups();
        let dialog = match view {
            DirectoryView::Providers | DirectoryView::Hover(_) => {
                let hover = match view {
                    DirectoryView::Hover(index) => Some(index),
                    DirectoryView::Providers | DirectoryView::Clients(_) => None,
                };
                let items = groups.iter().map(|g| (g.issuer, g.clients.len()));
                let list = crate::mcp_oauth::providers(items, hover, |_| |_, _, _| {}, window, cx);
                look::dialog("OAuth clients in roundhouse")
                    .width(look::DialogWidth::Wide)
                    .child(list)
                    .closes(look::button("oauth-close", look::ButtonKind::Quiet, look::ControlSize::Regular, "Close"))
            }
            DirectoryView::Clients(i) => {
                let group = &groups[i];
                let sample = Sample { clients: group.clients.clone(), ..Sample::default() };
                sample.dialog(&Screen::Clients(group.issuer.into()), window, cx)
            }
        };
        show(dialog, window, cx)
    })
}
