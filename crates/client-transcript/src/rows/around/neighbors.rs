use std::sync::Arc;

use client_core::Approval;
use client_core::follows::{NewsWords, Subject, words};
use client_core::session_log::{PromptState, SessionLog};
use client_core::tool_servers::ToolServerNames;
use client_ui::LiveChip;
use gpui_kit::SharedString;
use protocol::capability::approvals::{ApprovalMode, Asks, Decision};
use protocol::capability::asking::Question;
use protocol::client::reader::{Background, Body, Delivery, Field, Item};
use protocol::model::{Proposal, ProposalId, RevisionNumber, Seq};
use protocol::prompt::PromptFrom;
use reply::{Answer, Reply};
use settled::Settled;
use subagent::{Names, Subagent};

use super::failures::Failures;
use super::heard::{self, Heard};
use super::{nearby, reply, settled, subagent};
use crate::attachments;
use crate::attachments::Carried;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::answered::{ChatAnswers, Outcome};
use crate::rows::computer::Review;
use crate::rows::recorded::Recorded;
use crate::rows::{RetryControls, retry_controls};
use crate::transcript::{AtWork, IdleCache, Model, ProposalCall};

/// How far a turn looks for its start and the last reply it ended on, in rows.
pub(crate) const NEAR: usize = 64;

pub(in super::super) struct Around<'a> {
    pub(in super::super) blocks: Vec<BlockAround<'a>>,
    pub(in super::super) partial_body: bool,
    pub(in super::super) approval: Asking,
    pub(in super::super) asked: Option<Asked>,
    pub(in super::super) card: Option<gpui_kit::Entity<crate::QuestionCard>>,
    pub(in super::super) closes: Closes,
    pub(in super::super) carried: Vec<Carried>,
    pub(in super::super) prompt: PromptState,
    /// The prompt is drawn as the proposal's line, rather than as something the person said.
    pub(in super::super) answers: Option<Answers>,
    /// The sender of a prompt or the subject of a follow's news.
    pub(in super::super) prompt_chip: Option<LiveChip>,
    pub(in super::super) stopped_by: Option<LiveChip>,
    pub(in super::super) news: Option<(NewsWords, String)>,
    /// For a turn's end, which its card names, if the hub has said.
    pub(in super::super) agent: Option<SharedString>,
    /// For the newest turn's end. An older turn's say nothing of it, since only the newest can still be warm.
    pub(in super::super) cache: Option<IdleCache>,
    pub(in super::super) mode_before: Option<ApprovalMode>,
    pub(in super::super) open: bool,
    /// For a command on a connected computer that the person is being asked about.
    pub(in super::super) review: Option<Review>,
    /// The controls on the one failed request that's still actionable.
    pub(in super::super) retry: Option<RetryControls>,
    pub(in super::super) failures: Failures,
    /// For a turn's end, the reply it ended on, which its line says. `None` for one drawn as written.
    pub(in super::super) heard: Option<Heard>,
    pub(in super::super) tool_servers: ToolServerNames,
}

/// Whether an approval still has its card.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum Asking {
    Open,
    /// An answer is on its way to the hub.
    Answering,
    Settled,
}

pub(in super::super) struct Answers {
    pub(in super::super) by: Option<LiveChip>,
    pub(in super::super) id: ProposalId,
    pub(in super::super) revision: RevisionNumber,
    pub(in super::super) proposal: Option<Arc<Proposal>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) enum Closes {
    /// Nothing else does, or the request isn't loaded.
    Unsaid,
    /// A question's line, the command the person was asked about, or for a denial, the call it asked to make, whose
    /// result says it was denied.
    SaidElsewhere,
    /// Its call is in the subagent's work, so nothing in the chat says it.
    ForASubagent { tool: String, subagent: String },
}

impl Closes {
    fn read(m: &Model, item: &Item) -> Self {
        let Some(request) = &item.request else { return Self::Unsaid };
        if matches!(request.asks, Asks::Questions { .. } | Asks::Computer { .. }) {
            return Self::SaidElsewhere;
        }
        if let (Some(child), Asks::Call { call }) = (&request.asked_by, &request.asks) {
            let tool = ::transcript::calls::typed::title(call);
            return Self::ForASubagent { tool, subagent: m.subagent_called(child) };
        }
        if denied(&item.body) && request.denial_shown { Self::SaidElsewhere } else { Self::Unsaid }
    }
}

pub(in super::super) enum Asked {
    Native { questions: Vec<Question>, settled: Settled },
    Chat { answers: ChatAnswers, by: Option<LiveChip> },
}

pub(in super::super) struct BlockAround<'a> {
    pub(in super::super) position: usize,
    pub(in super::super) excerpt: bool,
    pub(in super::super) chunked: bool,
    pub(in super::super) key: ItemKey,
    pub(in super::super) fold: Fold,
    pub(in super::super) group: Option<(crate::rows::repeated::Member, bool)>,
    pub(in super::super) open: bool,
    /// For a result drawn on its own: itself.
    pub(in super::super) reply: Reply<'a>,
    pub(in super::super) background: Option<Background>,
    pub(in super::super) subagent: Option<Subagent<'a>>,
    pub(in super::super) names: Option<Names>,
    /// By the person's own name for it where it's one of the hub's.
    pub(in super::super) server: Option<SharedString>,
    /// `None` until the proposal's record has come.
    pub(in super::super) proposal: Option<ProposalCall>,
    pub(in super::super) directed: Option<crate::transcript::Directed>,
    pub(in super::super) unheard_from: Option<usize>,
}

/// The one the newest turn ended on, while the record says that turn failed, no turn has started since, and nothing has
/// been sent, which Retry would only repeat. The record comes apart from the chat's events, so a prompt recorded past
/// the turn's end takes Retry away too, and a second press can't send it again.
pub(crate) fn retry_at(log: &SessionLog, at_work: &AtWork) -> Option<Seq> {
    if !at_work.failed || log.has_prompts_waiting() || nearby::moved_on_after(log, at_work.reply_seq) {
        return None;
    }
    nearby::failed_request_ending(log, at_work.reply_seq)
}

impl<'a> Around<'a> {
    pub(in super::super) fn read(log: &SessionLog, m: &Model, message: Recorded<'a>) -> Self {
        let item = message.first;
        let (seq, body) = (item.order.id.seq, &item.body);
        let heard = heard::read(log, m, item);
        let blocks = message
            .blocks()
            .map(|(item, block)| {
                let position = usize::try_from(item.order.id.member).unwrap_or(usize::MAX);
                let key = crate::rows::key_of(item);
                let around = BlockAround::read(m, seq, block, key, Some(item));
                let unheard_from = heard.and_then(|heard| heard::unheard_in(heard, body, position, block));
                BlockAround { position, unheard_from, ..around }
            })
            .collect();
        let mut around = Around {
            blocks,
            partial_body: item.partials.iter().any(|p| p.field == Field::Body),
            approval: Asking::Settled,
            asked: None,
            card: None,
            closes: Closes::Unsaid,
            carried: Vec::new(),
            prompt: PromptState::Taken,
            answers: None,
            prompt_chip: None,
            stopped_by: None,
            news: None,
            agent: item.agent.map_or_else(
                || m.agent.clone(),
                |kind| m.records.agents().of(kind).map(|agent| SharedString::from(agent.name.clone())),
            ),
            cache: (seq == m.at_work.reply_seq).then(|| m.at_work.cache.clone()).flatten(),
            mode_before: None,
            open: false,
            review: None,
            retry: (m.retry_at == Some(seq)).then(|| retry_controls(seq.get()).allow_fresh(!m.fresh_unavailable)),
            failures: if m.alone.is_some() { Failures::Unrelated } else { Failures::read(log, &m.folds, item) },
            heard,
            tool_servers: m.tool_servers.clone(),
        };
        if let Body::AgentMode { .. } = body {
            around.mode_before = nearby::mode_before(log, item);
        }
        if matches!(body, Body::AgentCompacted { .. } | Body::GoalBlocked { .. }) {
            around.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
        }
        if let Body::Command(command) = body {
            around.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
            around.review = m.computers.review(command);
        }
        if let Body::UserPrompt { prompt, from, .. } = body {
            around.carried = attachments::carried(m, &prompt.files);
            around.prompt = log.prompt_state(seq);
            around.read_author(m, seq, from);
        }
        around.read_approval(m, item);
        around.read_question(log, m, item);
        if let Body::ApprovalResolved { .. } = body {
            around.closes = Closes::read(m, item);
        }
        around
    }

    pub(in super::super) fn approval_open(&self) -> bool {
        self.approval != Asking::Settled
    }

    fn read_approval(&mut self, m: &Model, item: &Item) {
        let Some(approval) = Approval::of_item(&item.body) else { return };
        let seq = item.order.id.seq;
        let is_open = item.approval.is_none()
            && (seq > m.approvals.through || m.approvals.open.iter().any(|open| open.seq == seq));
        let on_computer = crate::rows::computer::is_request(&item.body);
        self.approval = match is_open && (!on_computer || m.computers.has_card(seq)) {
            true if on_computer && m.computers.is_answering(seq) => Asking::Answering,
            true => Asking::Open,
            false => Asking::Settled,
        };
        if on_computer {
            self.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
        }
        if let Some(questions) = approval.questions().filter(|_| !self.approval_open()) {
            self.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
            self.asked = Some(Asked::Native { questions: questions.to_vec(), settled: Settled::read(item) });
        }
    }

    fn read_question(&mut self, log: &SessionLog, m: &Model, item: &Item) {
        let seq = item.order.id.seq;
        if let Body::QuestionAsked { questions, reply, withdrawn, .. } = &item.body {
            self.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
            if let Some(why) = withdrawn {
                let answers = ChatAnswers { questions: questions.clone(), outcome: Outcome::Withdrawn(why.clone()) };
                self.asked = Some(Asked::Chat { answers, by: None });
                return;
            }
            let delivery = (item.delivery != Delivery::Unreported).then(|| log.prompt_state(seq));
            let reply = if let Some(group) = m.questions.group(seq) {
                // A queued replacement or a reopened editor takes precedence over the earlier attempt.
                let Some(queued) = &group.queued else {
                    self.card.clone_from(&group.card);
                    if delivery == Some(PromptState::Dropped) {
                        self.prompt = PromptState::Dropped;
                    }
                    return;
                };
                self.prompt = PromptState::Waiting;
                Some(queued)
            } else {
                self.prompt = delivery.unwrap_or(PromptState::Taken);
                reply.as_ref().filter(|_| self.prompt != PromptState::Dropped).map(|sent| &sent.reply)
            };
            let by = reply.and_then(|r| r.by.as_ref()).and_then(|id| m.live_chip(seq, &Subject::Chat(id.clone())));
            let outcome = reply.cloned().map_or(Outcome::Unanswered, Outcome::Reply);
            let answers = ChatAnswers { questions: questions.clone(), outcome };
            self.asked = Some(Asked::Chat { answers, by });
        }
    }

    fn read_author(&mut self, m: &Model, seq: Seq, from: &PromptFrom) {
        match from {
            PromptFrom::ProposalResponse { proposal: id, revision, by } => {
                let proposal = m.proposals_by_id.get(id).cloned();
                let by = by.as_ref().and_then(|chat| m.live_chip(seq, &Subject::Chat(chat.clone())));
                self.answers = Some(Answers { id: id.clone(), revision: *revision, proposal, by });
            }
            PromptFrom::Session { session } => {
                // A missing sender keeps the ordinary prompt bubble.
                self.prompt_chip =
                    m.live_chip(seq, &Subject::Chat(session.clone())).filter(|chip| chip.destination().is_some());
            }
            PromptFrom::Follow { news, .. } => {
                use protocol::model::{ChatNews, FollowNews, StoppedBy};
                if let FollowNews::Chat { event, .. } = news
                    && let ChatNews::TurnStopped { stopped_by: StoppedBy::Chat { session }, .. } = event.as_ref()
                {
                    self.stopped_by = m.live_chip(seq, &Subject::Chat(session.clone()));
                }
                self.news = words(news).map(|words| {
                    self.prompt_chip = m.live_chip(seq, &words.subject);
                    let label = words.in_a_line(&m.records);
                    (words, label)
                });
            }
            PromptFrom::QuestionReply { .. } | PromptFrom::Person | PromptFrom::FreshContext | PromptFrom::Unknown => {}
        }
    }

    /// A closed call's images wait until it's opened.
    pub(in super::super) fn images(&self) -> Vec<&Carried> {
        let mut images: Vec<&Carried> = self.carried.iter().collect();
        for block in self.blocks.iter().filter(|block| block.open) {
            images.extend(block.reply.result().into_iter().flat_map(Answer::images));
            let lately = block.subagent.iter().flat_map(|subagent| &subagent.lately).filter(|(_, around)| around.open);
            images.extend(lately.flat_map(|(_, around)| around.reply.result().into_iter().flat_map(Answer::images)));
        }
        images
    }
}

/// Drawn as a call's line once it's no longer waiting, rather than as a card.
pub(in super::super) fn asks_questions(body: &Body) -> bool {
    Approval::of_item(body).is_some_and(|approval| approval.questions().is_some())
}

/// Whether `body` resolves an approval with a denial, or with a plan the agent is to keep planning, which says so as a
/// denial does.
pub(in super::super) fn denied(body: &Body) -> bool {
    let Body::ApprovalResolved { decision: Some(decision), .. } = body else { return false };
    matches!(**decision, Decision::Deny { .. } | Decision::KeepPlanning { .. })
}

#[cfg(test)]
impl<'a> Around<'a> {
    pub(in crate::rows) fn at(log: &'a SessionLog, m: &Model, seq: Seq) -> Self {
        let row = log.row_of(seq).unwrap();
        let message = Recorded::in_row(log, row).find(|message| message.first.order.id.seq == seq).unwrap();
        Self::read(log, m, message)
    }
}
