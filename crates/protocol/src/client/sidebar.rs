use serde::{Deserialize, Serialize};

use crate::client_to_hub::RPC_TIMEOUT;
pub use crate::model::SectionId;
use crate::model::{Rev, WorkspaceId};

struct SidebarEdits;

impl rrpc::Domain for SidebarEdits {
    type Key = ();

    const NAME: &'static str = "sidebar";
}

#[rrpc::service]
pub trait Sidebar {
    #[subscription]
    fn current() -> State<Sections, Sections>;

    #[rpc(timeout = RPC_TIMEOUT, ordering = SidebarEdits(()))]
    fn edit(edit: Edit) -> Command<EditOutcome>;
}

#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sections {
    #[n(1)]
    pub through: Rev,
    /// In sidebar order. Workspaces absent from every section are unsorted.
    #[n(2)]
    pub sections: Vec<Section>,
    /// Pinning preserves section membership.
    #[n(3)]
    pub pinned: Vec<WorkspaceId>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    #[n(1)]
    pub id: SectionId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub icon: Option<Icon>,
    #[n(4)]
    pub workspaces: Vec<WorkspaceId>,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    #[n(1)]
    Route,
    #[n(2)]
    ListChecks,
    #[n(3)]
    Star,
    #[n(4)]
    Flag,
    #[n(5)]
    Bookmark,
    /// One added since. The section is drawn without it.
    #[serde(other)]
    #[n(6)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    #[n(1)]
    Create {
        #[n(1)]
        name: String,
        #[n(2)]
        icon: Option<Icon>,
    },
    #[n(2)]
    Rename {
        #[n(1)]
        id: SectionId,
        #[n(2)]
        name: String,
        #[n(3)]
        icon: Option<Icon>,
    },
    #[n(3)]
    Remove {
        #[n(1)]
        id: SectionId,
    },
    /// None returns the workspace to Unsorted.
    #[n(4)]
    Move {
        #[n(1)]
        workspace: WorkspaceId,
        #[n(2)]
        section: Option<SectionId>,
    },
    /// None places the section last.
    #[n(5)]
    Reorder {
        #[n(1)]
        id: SectionId,
        #[n(2)]
        before: Option<SectionId>,
    },
    #[n(6)]
    Pin {
        #[n(1)]
        workspace: WorkspaceId,
        #[n(2)]
        pinned: bool,
    },
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditOutcome {
    #[n(1)]
    Applied,
    #[n(2)]
    Created {
        #[n(1)]
        id: SectionId,
    },
    #[n(3)]
    MissingSection,
    #[n(4)]
    MissingWorkspace,
    /// Section names follow the same rules as a typed workspace title.
    #[n(5)]
    InvalidName,
}

impl rrpc::Apply<Self> for Sections {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through.get() != through {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, next: Self, through: u64) -> rrpc::Result<()> {
        next.validate(through)?;
        *self = next;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> rrpc::Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}
