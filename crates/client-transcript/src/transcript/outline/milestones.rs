//! What belongs in a chat's outline: prompts you sent, prompts from another chat, compactions, and fresh-context
//! retries. Keeping this classification in one closed enum avoids catch-all entries while leaving drawing to the
//! outline views.

use client_core::records::Snapshot;
use client_core::session_log::SessionLog;
use client_ui::LiveChip;
use protocol::model::{CompactionLine, PromptFrom, PromptLine, Seq, SessionId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) kind: Kind,
    pub(super) row: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PromptSender {
    Person,
    /// `None` while the sending chat's record isn't held by this client.
    Chat(Option<LiveChip>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Counting from 1. Compactions and fresh-context retries aren't counted.
    Prompt {
        line: PromptLine,
        number: usize,
        sender: PromptSender,
    },
    FreshContext(PromptLine),
    Compaction(CompactionLine),
}

impl Line {
    pub(super) fn seq(&self) -> Seq {
        match &self.kind {
            Kind::Prompt { line, .. } | Kind::FreshContext(line) => line.seq(),
            Kind::Compaction(line) => line.seq,
        }
    }

    pub(super) fn is_prompt(&self) -> bool {
        matches!(self.kind, Kind::Prompt { .. })
    }

    pub(super) fn prompt(&self) -> Option<&PromptLine> {
        match &self.kind {
            Kind::Prompt { line, .. } => Some(line),
            Kind::FreshContext(_) | Kind::Compaction(_) => None,
        }
    }
}

enum PromptMilestone<'a> {
    Person,
    Chat(&'a SessionId),
    FreshContext,
}

fn classify_prompt(from: &PromptFrom) -> Option<PromptMilestone<'_>> {
    match from {
        PromptFrom::Person | PromptFrom::Unknown => Some(PromptMilestone::Person),
        PromptFrom::Session { session } => Some(PromptMilestone::Chat(session)),
        PromptFrom::FreshContext => Some(PromptMilestone::FreshContext),
        PromptFrom::QuestionReply { .. } | PromptFrom::ProposalResponse { .. } | PromptFrom::Follow { .. } => None,
    }
}

/// Returns the sorted outline lines and the sending chats whose records can rename or update a chip.
pub(super) fn collect(log: &SessionLog, records: &Snapshot) -> (Vec<Line>, Vec<SessionId>) {
    let mut senders = Vec::new();
    let mut number = 0;
    let prompts = log.prompt_lines().filter_map(|line| {
        let kind = match classify_prompt(line.author())? {
            PromptMilestone::Person => {
                number += 1;
                Kind::Prompt { line: line.clone(), number, sender: PromptSender::Person }
            }
            PromptMilestone::Chat(session) => {
                number += 1;
                senders.push(session.clone());
                Kind::Prompt {
                    line: line.clone(),
                    number,
                    sender: PromptSender::Chat(LiveChip::of_chat(records, session)),
                }
            }
            PromptMilestone::FreshContext => Kind::FreshContext(line.clone()),
        };
        Some(Line { row: log.prompt_row(line), kind })
    });
    let compactions =
        log.compaction_lines().map(|line| Line { row: log.compaction_row(line), kind: Kind::Compaction(line.clone()) });
    let mut lines: Vec<Line> = prompts.chain(compactions).collect();
    // Stable, so a compaction a hub without places puts in a prompt's row stays after it.
    lines.sort_by_key(|line| line.row);
    (lines, senders)
}
