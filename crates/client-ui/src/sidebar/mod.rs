mod archive;
mod filter;
mod group;
mod heading;
mod hub;
mod plus;
mod row;

pub use archive::{ArchiveDetails, archive_details, archive_warning, archiving};
pub use filter::ProjectPicker;
pub use group::{Folds, GroupHeading, HEADING_SIZE, ROW_PAD, ROW_SIZE, automatic_heading, empty_project};
pub use heading::{
    add_menu, clear_filter, filter_projects, group_and_sort, project_action, section_action, sliders, toolbar,
};
pub use hub::{compact_hub, retry_hub, start_hub};
pub use plus::{WorkspacePlus, workspace_plus};
pub use row::{MARK_GAP, WorkspaceRow, lines, title_inset};

#[cfg(feature = "testing")]
mod layouts;
#[cfg(feature = "testing")]
mod rows;

#[cfg(feature = "testing")]
pub use layouts::{PlusView, SectionView, Shortcut, SidebarView, WorkspaceSidebar, workspace_sidebar};
#[cfg(feature = "testing")]
pub use rows::ProjectTip;

#[cfg(test)]
mod tests;
