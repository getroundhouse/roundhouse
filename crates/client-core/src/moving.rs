use protocol::model::WorkspaceStatus;

pub fn doing(status: WorkspaceStatus) -> Option<&'static str> {
    match status {
        WorkspaceStatus::Archiving => Some("Archiving…"),
        WorkspaceStatus::Restoring => Some("Restoring…"),
        WorkspaceStatus::Creating | WorkspaceStatus::Ready | WorkspaceStatus::Archived | WorkspaceStatus::Unknown => {
            None
        }
    }
}
