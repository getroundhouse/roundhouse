//! What Settings' pages are, and what a search leaves of them.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AnyElement, SharedString};

use super::ModelPage;
use super::rows::Setting;
use super::settings_view::Within;

/// A settings page, known by what it's for rather than by what it says.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum PageId {
    General,
    HubGeneral,
    Updates,
    HubUpdates,
    /// What macOS lets the hub's agents do. `Permissions` is what it lets the app do.
    HubPermissions,
    RoundhouseLink,
    ArchivedProjects,
    Voice,
    Notifications,
    ComputerAccess,
    Permissions,
    Agents,
    Models(ModelPage),
    Git,
    Providers,
    ToolServers(protocol::model::ProjectId),
    ProjectGeneral(protocol::model::ProjectId),
    Repositories(protocol::model::ProjectId),
    Machines(protocol::model::ProjectId),
    WorkspaceScripts(protocol::model::ProjectId),
    Credentials(protocol::model::ProjectId),
}

impl PageId {
    pub(super) fn row_id(&self) -> SharedString {
        match self {
            PageId::ProjectGeneral(id)
            | PageId::Repositories(id)
            | PageId::Machines(id)
            | PageId::WorkspaceScripts(id)
            | PageId::ToolServers(id)
            | PageId::Credentials(id) => {
                return format!("settings-page-project-{id}").into();
            }
            PageId::ArchivedProjects => "settings-archived-projects",
            PageId::Updates => "settings-page-updates",
            PageId::HubUpdates => "settings-page-hub-updates",
            PageId::HubGeneral => "settings-page-hub-general",
            PageId::General => "settings-page-general",
            PageId::Voice => "settings-page-voice",
            PageId::ComputerAccess => "settings-page-computer-access",
            PageId::Notifications => "settings-page-notifications",
            PageId::Permissions => "settings-page-permissions",
            PageId::HubPermissions => "settings-page-hub-permissions",
            PageId::RoundhouseLink => "settings-page-roundhouse-link",
            PageId::Agents => "settings-page-agents",
            PageId::Models(_) => "settings-page-models",
            PageId::Git => "settings-page-git",
            PageId::Providers => "settings-page-providers",
        }
        .into()
    }
}

pub(super) struct Page {
    pub(super) id: PageId,
    pub(super) name: SharedString,
    pub(super) icon: Lucide,
    pub(super) body: Body,
}

pub(super) enum Body {
    /// A search narrows them to those that match it. `about` is said under the page's name.
    Settings { about: Option<SharedString>, settings: Vec<Setting> },
    /// A search finds it whole, by the page's name or by what it's `about`, since a setting's row can't show it.
    Own { about: &'static str, draw: Draw },
}

impl Body {
    pub(super) fn settings(settings: Vec<Setting>) -> Self {
        Self::Settings { about: None, settings }
    }
}

type Draw = Box<dyn Fn(&Within) -> AnyElement>;

pub(super) struct Section {
    pub(super) heading: &'static str,
    pub(super) pages: Vec<Page>,
}

impl Page {
    /// Whether `search` left anything on the page.
    pub(super) fn narrow(&mut self, search: &str) -> bool {
        match &mut self.body {
            Body::Settings { settings, .. } => {
                settings.retain(|setting| setting.matches(search));
                !settings.is_empty()
            }
            Body::Own { about, .. } => matches(search, &[&self.name, about]),
        }
    }
}

impl Setting {
    pub(super) fn matches(&self, search: &str) -> bool {
        matches(search, &[self.name, self.does])
    }
}

/// Whether `search` is in any of `said`, in any case. A search of nothing is in everything.
fn matches(search: &str, said: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    said.iter().any(|said| said.to_lowercase().contains(&search))
}

/// A page with nothing left on it goes, and so does a heading with no page left under it.
pub(super) fn found(mut sections: Vec<Section>, search: &str) -> Vec<Section> {
    for section in &mut sections {
        section.pages.retain_mut(|page| page.narrow(search));
    }
    sections.retain(|section| !section.pages.is_empty());
    sections
}

/// The first page the search leaves, if it has left nothing on the chosen one, which stays chosen.
pub(super) fn shown(sections: &[Section], chosen: Option<PageId>) -> Option<&Page> {
    let pages = || sections.iter().flat_map(|section| &section.pages);
    let chosen = chosen.map(|id| match id {
        PageId::Models(_) => PageId::Models(ModelPage::All),
        id => id,
    });
    chosen.and_then(|id| pages().find(|page| page.id == id)).or_else(|| pages().next())
}
