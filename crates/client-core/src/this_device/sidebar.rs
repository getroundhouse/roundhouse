use std::collections::BTreeSet;

use protocol::model::{ProjectId, SectionId};
use serde::{Deserialize, Serialize};

use crate::workspace_order::Sort;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarPreferences {
    #[serde(rename = "sidebar_layout")]
    pub layout: Layout,
    #[serde(rename = "sidebar_sort")]
    pub sort: Sort,
    #[serde(rename = "sidebar_filter")]
    pub filter: Option<ProjectId>,
    pub collapsed_sections: BTreeSet<SectionId>,
    pub collapsed_projects: BTreeSet<ProjectId>,
    /// Projects left out follow in the hub's order.
    pub project_order: Vec<ProjectId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Status,
    Sections,
    Recent,
    #[default]
    #[serde(other)]
    Project,
}

impl Layout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Status => "Status",
            Self::Sections => "My sections",
            Self::Recent => "Activity date",
        }
    }
}
