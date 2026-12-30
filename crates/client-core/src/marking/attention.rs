use protocol::client::chat_lists::{ChatRow, Work, WorkspaceRow};
use protocol::model::{ArchiveFilter, SetupStatus, WorkspaceStatus};

/// Independent counts of open chats, except that each unanswered question card counts separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Alerts {
    pub unread: u32,
    pub waiting_for_approval: u32,
    pub stopped_short: u32,
    pub open_questions: u32,
    pub setup_failed: bool,
}

impl Alerts {
    /// The index supplies the totals even when no client is following the workspace's chats.
    pub fn workspace(row: &WorkspaceRow) -> Self {
        let activity = &row.activity;
        Self {
            unread: if row.status == WorkspaceStatus::Archived { 0 } else { activity.unread },
            waiting_for_approval: activity.waiting_for_approval,
            stopped_short: activity.stopped_short,
            open_questions: activity.open_questions,
            setup_failed: matches!(row.setup, SetupStatus::Failed { .. }),
        }
    }

    /// A workspace's `ChatList` includes closed chats so the person can reopen them.
    pub fn chat(row: &ChatRow) -> Self {
        if !row.is_open() {
            return Self::default();
        }
        Self {
            unread: u32::from(row.unread()),
            waiting_for_approval: u32::from(row.waiting),
            stopped_short: u32::from(row.work == Work::Failed),
            open_questions: row.open_questions,
            setup_failed: false,
        }
    }

    /// Discount only the chat being marked read on this device.
    #[must_use]
    pub fn after_read(mut self) -> Self {
        self.unread = self.unread.saturating_sub(1);
        self
    }

    pub fn needs_a_look(self) -> bool {
        self.unread > 0 || self.waiting_for_approval > 0
    }
}

pub fn needs_notification_badge(row: &WorkspaceRow) -> bool {
    let alerts = Alerts::workspace(row);
    ArchiveFilter::Hide.lists(row.status) && (alerts.needs_a_look() || alerts.stopped_short > 0)
}
