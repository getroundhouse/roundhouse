use serde::{Deserialize, Serialize};

use super::super::{
    AccountId, AccountSource, ApprovalId, DecisionDraft, Draft, Follow, ModelName, QueuedPrompt, Rev, Seq, SessionId,
    StartedBy, Title, TitleSource, WorkspaceId,
};
use crate::capability::approvals::ApprovalMode;
use crate::capability::settings::{Effort, Settings};
use crate::event::{AgentTask, TaskKind, TurnOutcome};

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    #[n(1)]
    Claude,
    #[n(2)]
    Codex,
    #[n(3)]
    Antigravity,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

impl AgentKind {
    /// Every known kind, in the order they're offered.
    pub const ALL: [AgentKind; 3] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Antigravity];

    pub fn as_str(self) -> &'static str {
        match self {
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Antigravity => "antigravity",
            AgentKind::Unknown => "unknown",
        }
    }

    pub fn executable(self) -> &'static str {
        if self == Self::Antigravity { "agy" } else { self.as_str() }
    }

    pub fn parse(name: &str) -> Option<AgentKind> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// `Unknown`, a status from a newer peer, is in none of the groupings its methods make, since this build can't tell
/// what it claims of the agent.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Idle,
    Running,
    WaitingApproval,
    /// The agent went away mid-turn. The next prompt resumes the conversation.
    Interrupted,
    /// The turn has ended, and work the agent started in the background, such as a command, is still going. The
    /// agent picks up again by itself when it finishes, and a prompt starts a turn meanwhile.
    Background,
    #[serde(other)]
    Unknown,
}

impl SessionStatus {
    /// Work left in the background isn't a turn, and when the agent picks up again after it, that's a new turn.
    pub fn in_turn(self) -> bool {
        match self {
            SessionStatus::Running | SessionStatus::WaitingApproval => true,
            SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Background | SessionStatus::Unknown => {
                false
            }
        }
    }

    pub fn is_active(self) -> bool {
        match self {
            SessionStatus::Running | SessionStatus::WaitingApproval | SessionStatus::Background => true,
            SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Unknown => false,
        }
    }

    pub fn only_waits(self, background: &[AgentTask]) -> bool {
        self == SessionStatus::Background
            && !background.is_empty()
            && background.iter().all(|task| task.kind == TaskKind::Wait)
    }

    /// A wait alone does not count because the next hub keeps it and can start the agent when it ends.
    pub fn counts_as_running(self, background: &[AgentTask]) -> bool {
        self.is_active() && !self.only_waits(background)
    }

    /// The chat ends with the working line only then, and only then do the agent's requests keep the cache warm.
    pub fn is_working(self) -> bool {
        match self {
            SessionStatus::Running => true,
            SessionStatus::Idle
            | SessionStatus::WaitingApproval
            | SessionStatus::Interrupted
            | SessionStatus::Background
            | SessionStatus::Unknown => false,
        }
    }

    /// A turn ends by coming to one of these. An agent that went away mid-turn isn't between turns, since its turn
    /// never ended.
    pub fn between_turns(self) -> bool {
        match self {
            SessionStatus::Idle | SessionStatus::Background => true,
            SessionStatus::Running
            | SessionStatus::WaitingApproval
            | SessionStatus::Interrupted
            | SessionStatus::Unknown => false,
        }
    }

    /// Work in the background isn't done, since the agent picks up again by itself when it finishes, so a queued prompt
    /// waits for it.
    pub fn is_done(self) -> bool {
        match self {
            SessionStatus::Idle | SessionStatus::Interrupted => true,
            SessionStatus::Running
            | SessionStatus::WaitingApproval
            | SessionStatus::Background
            | SessionStatus::Unknown => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    pub workspace_id: WorkspaceId,
    pub agent: AgentKind,
    /// What the running run claims, from when it says until it exits. A client offers these, and what the chat's kind
    /// claims when there are none. *Unconfirmed:* that they go with the run, and what a client offers then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_capabilities: Option<super::super::RunCapabilities>,
    pub model: ModelName,
    /// One the agent went into by itself, which its kind doesn't offer, can be one this build doesn't know.
    pub mode: ApprovalMode,
    pub effort: Effort,
    #[serde(default, skip_serializing_if = "crate::capability::settings::Speed::is_standard")]
    pub speed: crate::capability::settings::Speed,
    pub status: SessionStatus,
    /// The newest event when this copy was read. Every event moves it and `updated_at_ms`, and the feed doesn't
    /// announce that, so the log says how far a session has got.
    pub last_seq: Seq,
    pub created_at_ms: i64,
    #[serde(default, skip_serializing_if = "StartedBy::is_person")]
    pub started_by: StartedBy,
    pub updated_at_ms: i64,
    /// `None` until its first prompt or a rename.
    #[serde(default, deserialize_with = "Title::deserialize_optional")]
    pub title: Option<Title>,
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// The event that ended the newest turn, 0 until one has. It moves with a change of status, so the feed announces
    /// it.
    #[serde(default)]
    pub reply_seq: Seq,
    /// `None` until a turn has ended, and for one that ended without saying.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_outcome: Option<TurnOutcome>,
    /// `None` until a turn has started, and for a chat whose newest turn started before the hub kept this. It moves
    /// with a change of status, so the feed announces it.
    #[serde(default)]
    pub turn_started_at_ms: Option<i64>,
    /// When the person last sent a prompt, as it's sent or queued rather than when the queue sends it, or answered a
    /// question or an approval. `None` until then, and for a chat last sent something before the hub kept this.
    #[serde(default)]
    pub user_active_at_ms: Option<i64>,
    /// How far the person has read, so a reply past it is unread.
    #[serde(default)]
    pub read_seq: Seq,
    /// Empty once the agent has gone, since it takes that work with it.
    #[serde(default)]
    pub background_tasks: Vec<AgentTask>,
    /// The open ones, oldest first. A client of a build from before follows reads none, since it reads `waits`.
    /// Goes at client protocol 7: a hub of the build before sends them as `waits`.
    #[serde(default, alias = "waits")]
    pub follows: Vec<Follow>,
    /// For a chat on a login the hub holds, the account the chat is on, which a moved chat names before its agent
    /// launches there. Otherwise the account its newest launch ran under, which for an ambient login can differ at
    /// each launch. `None` until an agent has launched or the chat has been moved, when the login can't be told, while
    /// the worker is asked about an ambient one, and for a chat that hasn't launched since before the hub kept this.
    /// It stays once the agent has gone.
    #[serde(default)]
    pub account: Option<AccountId>,
    /// Where every launch, resume and title call of the chat's agent takes its login: the hub, for `account`, or the
    /// ambient login of the workspace's machine. The first launch takes its kind's default, or the ambient login while
    /// the kind has none, once the worker says whose that is. One whose ambient login nobody can say stays on none.
    /// After that only moving the chat changes it, to the hub, as
    /// [`SessionAssignAccount`](crate::client::sessions::SessionAssignAccount) says, and changing the default or adding
    /// a login doesn't. A chat whose login has ended can't launch until it's renewed or the chat is moved.
    ///
    /// `None` until the chat's agent first launches, and for a chat on none from before sources, whose next launch
    /// takes its kind's default. The hub's with no `account` reads as `None` too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_source: Option<AccountSource>,
    /// Oldest first.
    #[serde(default)]
    pub queued: Vec<QueuedPrompt>,
    /// The queue waits for the person, as [`QueuedPrompt`] says.
    #[serde(default)]
    pub queue_held: bool,
    /// Whether Automatic chose the account at the chat's first launch, rather than a default or the person moving it,
    /// as [`Choice::Automatic`](crate::client::accounts::Choice::Automatic) says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub placed_automatically: bool,
    /// Automatic found no account with usage to spare as the agent was to start, so what was sent was dropped. Until a
    /// move or a launch puts the chat on an account.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_an_account: bool,
    #[serde(default, skip_serializing_if = "super::super::Interaction::is_typing")]
    pub interaction: super::super::Interaction,
    /// Empty once the chat is closed.
    #[serde(default, skip_serializing_if = "Draft::is_empty")]
    pub draft: Draft,
    /// One for a request that has gone means nothing. `None` once the chat is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_draft: Option<DecisionDraft>,
    /// Oldest first, changed in the same commit as the event that changes them.
    pub open_approvals: Vec<OpenApproval>,
    /// The prompts the agent has yet to take or drop, a compaction asked for included, oldest first, changed in the
    /// same commit as the event that changes them. Until it's empty the queue doesn't send and a compaction is
    /// refused. `None` where the hub can't read them, which leaves a compaction to the hub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untaken: Option<Vec<Seq>>,
    /// Whether there's a conversation to compact. `None` where that's not known, which leaves a compaction to the hub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_opened: Option<bool>,
    pub rev: Rev,
    /// The next choice in the picker. Older hubs only report the settings in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer: Option<Box<crate::prompt::ComposerSelection>>,
    #[serde(default)]
    pub title_source: TitleSource,
}

/// What keeps a chat from switching agents, as far as the hub's session record says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchBlock {
    Turn,
    Background,
    Queue,
    Unavailable,
}

/// What asking the agent to compact would do, as [`Session::asking_to_compact`] reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskingToCompact {
    Now,
    /// Queues it, since the agent compacts only once its turn is done.
    AfterTheTurn,
    /// Nothing more, since a compaction is queued already.
    QueuedAlready,
    /// The hub refuses it, since the agent hasn't had a turn.
    NothingToCompact,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenApproval {
    pub seq: Seq,
    pub approval_id: ApprovalId,
}

impl Session {
    pub fn composer_selection(&self) -> crate::prompt::ModelSelection {
        self.composer
            .as_ref()
            .map_or_else(|| crate::prompt::ModelSelection::execution(self), |choice| choice.selection.clone())
    }

    pub fn switch_block(&self) -> Option<SwitchBlock> {
        self.delivery_block().or_else(|| (!self.queued.is_empty()).then_some(SwitchBlock::Queue))
    }

    /// Waiting entries carry their own choices. A prompt already handed to the worker must settle first.
    pub fn delivery_block(&self) -> Option<SwitchBlock> {
        if !self.is_open() || self.status == SessionStatus::Unknown {
            Some(SwitchBlock::Unavailable)
        } else if !self.open_approvals.is_empty() || self.status.in_turn() {
            Some(SwitchBlock::Turn)
        } else if !self.status.is_done() || !self.background_tasks.is_empty() || !self.follows.is_empty() {
            Some(SwitchBlock::Background)
        } else if self.untaken.as_ref().is_some_and(|prompts| !prompts.is_empty()) {
            Some(SwitchBlock::Queue)
        } else {
            None
        }
    }

    /// What asking the agent to compact would do, as far as the record says. The hub has the last word.
    pub fn asking_to_compact(&self) -> AskingToCompact {
        let untaken = self.untaken.as_ref().is_some_and(|untaken| !untaken.is_empty());
        if self.queued.iter().any(|queued| queued.compaction.is_some()) {
            AskingToCompact::QueuedAlready
        } else if self.status.in_turn() || untaken {
            AskingToCompact::AfterTheTurn
        } else if self.agent_opened == Some(false) {
            AskingToCompact::NothingToCompact
        } else {
            AskingToCompact::Now
        }
    }

    pub fn settings(&self) -> Settings {
        Settings {
            model: Some(self.model.clone()),
            mode: Some(self.mode),
            effort: Some(self.effort.clone()),
            ..Settings::default()
        }
    }

    pub fn unread(&self) -> bool {
        self.reply_seq > self.read_seq
    }

    /// Its agent is at work, or the hub follows something for it, which closing the chat would stop either way.
    pub fn has_work_going_on(&self) -> bool {
        self.status.is_active() || !self.follows.is_empty()
    }

    /// Whether the chat was stopped or its turn failed, so it needs the person until a turn starts again.
    pub fn stopped_short(&self) -> bool {
        self.status == SessionStatus::Interrupted || self.turn_failed()
    }

    /// A turn started since hasn't ended, so the reply is still the failed one's, and the status says it's past.
    pub fn turn_failed(&self) -> bool {
        self.reply_outcome == Some(TurnOutcome::Error) && self.status.between_turns()
    }

    pub fn has_reply(&self) -> bool {
        self.reply_seq != Seq::default()
    }

    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or("Untitled")
    }

    /// Closing a chat stops its agent, and nothing can be sent to it until it's reopened.
    pub fn is_open(&self) -> bool {
        self.closed_at_ms.is_none()
    }

    /// Only what the person did counts, so it doesn't move as the agent works. For a chat last sent something before
    /// the hub kept that, it's when the newest turn started, which a prompt mostly starts.
    pub fn last_active_at_ms(&self) -> i64 {
        let sent = self.user_active_at_ms.or(self.turn_started_at_ms);
        sent.map_or(self.created_at_ms, |sent| sent.max(self.created_at_ms))
    }

    /// The chat a workspace opens on, so every client opens the same one.
    pub fn last_worked_in<'a>(chats: impl IntoIterator<Item = &'a Session>) -> Option<&'a Session> {
        chats.into_iter().max_by_key(|chat| (chat.last_active_at_ms(), chat.created_at_ms))
    }
}

impl Session {
    pub fn hub_account(&self) -> Option<&AccountId> {
        self.account.as_ref().filter(|_| self.account_source == Some(AccountSource::Hub))
    }

    /// How a hub lists chats and a client shows a workspace's, so the newest open chat, which a hub gives a workspace
    /// that's asked to have one, is the last open one.
    pub fn oldest_first(&self, other: &Session) -> std::cmp::Ordering {
        (self.created_at_ms, &self.id).cmp(&(other.created_at_ms, &other.id))
    }
}
