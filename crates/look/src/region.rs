//! Named here since the app and `client-transcript` each mark some, and `client-transcript` can't depend on the app.

use gpui_kit::base::ObservedElement;
use gpui_kit::{Div, Stateful, TestSupportExt as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    LeftSidebar,
    RightSidebar,
    Header,
    TabBar,
    OpenFile,
    FileBar,
    /// A path the file bar has cut short, whole.
    FilePath,
    Terminal,
    Proposal,
    Composer,
    Queue,
    Goal,
    Steps,
    SetupLog,
    PushLine,
    ReserveLine,
    AccountWait,
    Transcript,
    Outline,
    FindBar,
    LatestButton,
    /// What the agent asks in the composer's place: a question, or to use a tool.
    Question,
    ConversationBar,
    EditPreview,
    TurnCard,
    ContextCard,
    ToolServersCard,
    UsageCard,
    DictationCard,
    ConversationCard,
    AgentPicker,
    ReadAloudCard,
    Home,
    UpdateDetails,
    WorkspaceCard,
    WarningsCard,
    AccountCard,
    BuildLineCard,
    CheckoutDetails,
    ReferenceCard,
}

impl Region {
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Region::LeftSidebar => "left-sidebar",
            Region::RightSidebar => "right-sidebar",
            Region::Header => "workspace-header",
            Region::TabBar => "tab-bar",
            Region::OpenFile => "open-file",
            Region::FileBar => "file-bar",
            Region::FilePath => "file-path-card",
            Region::Terminal => "terminal",
            Region::Proposal => "proposal",
            Region::Composer => "composer",
            Region::Queue => "queue",
            Region::Goal => "goal",
            Region::Steps => "steps",
            Region::SetupLog => "setup-log-text",
            Region::PushLine => "push-line",
            Region::ReserveLine => "reserve-line",
            Region::AccountWait => "account-wait",
            Region::Transcript => "transcript",
            Region::Outline => "outline",
            Region::FindBar => "find-bar",
            Region::LatestButton => "latest-button",
            Region::Question => "question",
            Region::ConversationBar => "conversation-bar",
            Region::EditPreview => "edit-preview",
            Region::TurnCard => "turn-card",
            Region::ContextCard => "context-card",
            Region::ToolServersCard => "mcp-card",
            Region::UsageCard => "usage-card",
            Region::DictationCard => "dictation-card",
            Region::AgentPicker => "agent-picker-panel",
            Region::ConversationCard => "conversation-card",
            Region::ReadAloudCard => "read-aloud-card",
            Region::Home => "home-page",
            Region::UpdateDetails => "update-details-card",
            Region::WorkspaceCard => "workspace-card",
            Region::WarningsCard => "warnings-card",
            Region::AccountCard => "account-card",
            Region::BuildLineCard => "build-line-card",
            Region::CheckoutDetails => "checkout-details-card",
            Region::ReferenceCard => "reference-card",
        }
    }
}

/// Outside tests it only gives the element the ID, and returns the type `.id(…).test_support()` would, so it's built on
/// in the same ways.
pub trait InRegion {
    #[must_use]
    fn region(self, region: Region) -> ObservedElement<Stateful<Div>>;
}

impl InRegion for Div {
    fn region(self, region: Region) -> ObservedElement<Stateful<Div>> {
        gpui_kit::InteractiveElement::id(self, region.id()).test_support()
    }
}
