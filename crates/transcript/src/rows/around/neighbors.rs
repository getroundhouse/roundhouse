use std::sync::Arc;

use client_core::calls::Recorded;
use client_core::follows::{NewsWords, Subject, words};
use client_core::session_log::{PromptState, SessionLog};
use client_core::tool_servers::ToolServerNames;
use client_core::{Approval, ToolUseAsked};
use client_ui::LiveChip;
use gpui_kit::SharedString;
use protocol::capability::approvals::{ApprovalMode, Decision};
use protocol::capability::asking::Question;
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::{ApprovalId, Proposal, ProposalId, RevisionNumber, Seq, ToolUseId};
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
use crate::rows::{RetryControls, retry_controls};
use crate::transcript::{AtWork, Directed, DirectedKind, IdleCache, Model, ProposalCall};

/// A result follows its call within a few events. One further away is drawn where it is.
pub(crate) const NEAR: usize = 64;

pub(in super::super) struct Around {
    pub(in super::super) blocks: Vec<BlockAround>,
    pub(in super::super) approval_open: bool,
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
    /// The controls on the one failed request that's still actionable.
    pub(in super::super) retry: Option<RetryControls>,
    pub(in super::super) failures: Failures,
    /// For a turn's end, the reply it ended on, which its line says. `None` for one drawn as written.
    pub(in super::super) heard: Option<Heard>,
    pub(in super::super) tool_servers: ToolServerNames,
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
    /// A question's line, or for a denial, the call it asked to make, whose result says it was denied.
    SaidElsewhere,
    /// Its call is in the subagent's work, so nothing in the chat says it.
    ForASubagent { tool: String, subagent: String },
}

impl Closes {
    pub(super) fn read(log: &SessionLog, m: &Model, seq: Seq, id: &ApprovalId, denied: bool) -> Self {
        let asked = |event: &&SessionEvent| {
            let EventBody::ApprovalRequested { approval_id, .. } = &event.body else { return false };
            approval_id == id
        };
        let Some(request) = nearby::events_before(log, seq, NEAR).find(asked) else { return Closes::Unsaid };
        if asks_questions(&request.body) {
            return Closes::SaidElsewhere;
        }
        let Some(asked) = ToolUseAsked::of(&request.body) else { return Closes::Unsaid };
        if let Some(subagent) = asked.asked_by {
            return Closes::ForASubagent { tool: asked.tool, subagent: m.subagent_called(subagent) };
        }
        // A call's line says only that it was denied, so a request cancelled or allowed says so itself, whatever its
        // call's result says, as one from a log an adapter wrote wrongly might.
        let EventBody::ApprovalRequested { tool_use_id: Some(call), .. } = &request.body else { return Closes::Unsaid };
        if !denied {
            return Closes::Unsaid;
        }
        // Read from the blocks themselves, rather than through `Returned`, which would read every result nearby whole
        // to find the one that answers the call.
        let denied = |block: &ContentBlock| match block {
            ContentBlock::CallResult { tool_use_id, denied, .. } => tool_use_id == call && denied.is_some(),
            ContentBlock::Text { .. }
            | ContentBlock::Thinking { .. }
            | ContentBlock::Call { .. }
            | ContentBlock::Image { .. }
            | ContentBlock::Unknown => false,
        };
        let said = nearby::events_after(log, seq, NEAR).any(|event| blocks_of(&event.body).iter().any(denied));
        if said { Closes::SaidElsewhere } else { Closes::Unsaid }
    }
}

pub(in super::super) enum Asked {
    Native { questions: Vec<Question>, settled: Settled },
    Chat { answers: ChatAnswers, by: Option<LiveChip> },
}

pub(in super::super) struct BlockAround {
    pub(in super::super) key: ItemKey,
    pub(in super::super) fold: Fold,
    pub(in super::super) group: Option<(crate::rows::repeated::Member, bool)>,
    pub(in super::super) open: bool,
    /// For a result drawn on its own: itself.
    pub(in super::super) reply: Reply,
    pub(in super::super) subagent: Option<Subagent>,
    pub(in super::super) names: Option<Names>,
    /// By the person's own name for it where it's one of the hub's.
    pub(in super::super) server: Option<SharedString>,
    /// `None` until the proposal's record has come.
    pub(in super::super) proposal: Option<ProposalCall>,
    pub(in super::super) directed: Option<crate::transcript::Directed>,
    pub(in super::super) with_call: bool,
    pub(in super::super) unheard_from: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Opening {
    /// Folds open as the person left them, or as their kind starts.
    AsChosen,
    /// Every fold open, as finding reads them, since it opens what a match is in.
    All,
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

impl Around {
    pub(in super::super) fn read(log: &SessionLog, m: &Model, seq: Seq, body: &EventBody) -> Self {
        Self::read_as(log, m, seq, body, Opening::AsChosen)
    }

    pub(in super::super) fn read_as(log: &SessionLog, m: &Model, seq: Seq, body: &EventBody, opening: Opening) -> Self {
        let heard = heard::read(log, m, seq, body);
        let blocks = (blocks_of(body).iter().enumerate())
            .map(|(position, block)| {
                let around = BlockAround::read(log, m, seq, block, block_key(seq, body, position), opening);
                let unheard_from = heard.and_then(|heard| heard::unheard_in(heard, body, position, block));
                BlockAround { unheard_from, ..around }
            })
            .collect();
        let mut around = Around {
            blocks,
            approval_open: false,
            asked: None,
            card: None,
            closes: Closes::Unsaid,
            carried: Vec::new(),
            prompt: PromptState::Taken,
            answers: None,
            prompt_chip: None,
            stopped_by: None,
            news: None,
            agent: log.answered_by(seq).map_or_else(
                || m.agent.clone(),
                |kind| m.records.agents().of(kind).map(|agent| SharedString::from(agent.name.clone())),
            ),
            cache: (seq == m.at_work.reply_seq).then(|| m.at_work.cache.clone()).flatten(),
            mode_before: None,
            open: false,
            retry: (m.retry_at == Some(seq)).then(|| retry_controls(seq.get()).allow_fresh(!m.fresh_unavailable)),
            failures: Failures::read(log, &m.folds, seq, body),
            heard,
            tool_servers: m.tool_servers.clone(),
        };
        if let EventBody::AgentMode { .. } = body {
            around.mode_before = nearby::mode_before(log, seq);
        }
        if matches!(body, EventBody::AgentCompacted { .. } | EventBody::GoalBlocked { .. }) {
            around.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
        }
        if let EventBody::UserPrompt { prompt, from, .. } = body {
            around.carried = attachments::carried(m, &prompt.files);
            around.prompt = log.prompt_state(seq);
            around.read_author(m, seq, from);
        }
        if let EventBody::ApprovalRequested { approval_id, .. } = body {
            around.approval_open = log
                .open_approvals(&m.approvals)
                .iter()
                .any(|e| matches!(&e.body, EventBody::ApprovalRequested { approval_id: id, .. } if id == approval_id));
            let questions = Approval::of(body).and_then(|approval| approval.questions().map(<[Question]>::to_vec));
            if let Some(questions) = questions.filter(|_| !around.approval_open) {
                around.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
                around.asked = Some(Asked::Native { questions, settled: Settled::read(log, seq, approval_id) });
            }
        }
        around.read_question(log, m, seq, body);
        if let EventBody::ApprovalResolved { approval_id, .. } = body {
            around.closes = Closes::read(log, m, seq, approval_id, denied(body));
        }
        around
    }

    fn read_question(&mut self, log: &SessionLog, m: &Model, seq: Seq, body: &EventBody) {
        if let EventBody::QuestionAsked { questions, reply, withdrawn, .. } = body {
            self.open = m.folds.is_open(&ItemKey::Event(seq, 0), Fold::Output);
            if let Some(why) = withdrawn {
                let answers = ChatAnswers { questions: questions.clone(), outcome: Outcome::Withdrawn(why.clone()) };
                self.asked = Some(Asked::Chat { answers, by: None });
                return;
            }
            let delivery = reply.as_ref().map(|sent| log.prompt_state(sent.prompt));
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

impl BlockAround {
    pub(in super::super) fn read(
        log: &SessionLog,
        m: &Model,
        seq: Seq,
        block: &ContentBlock,
        key: ItemKey,
        opening: Opening,
    ) -> Self {
        let fold = Fold::of(block);
        let all = opening == Opening::All;
        let group = m.groups.member(&key).map(|member| {
            let open = all || m.folds.is_open(member.key(), Fold::Calls);
            (member, open)
        });
        let open = all || m.folds.is_open(&key, fold);
        // Drawn with its call when the call is close enough before it to have found it.
        let with_call = matches!(block, ContentBlock::CallResult { tool_use_id, .. }
            if drawn_with_its_call(log, seq, tool_use_id).is_some());
        let server = Recorded::of(block).and_then(|call| call.server());
        let server = server.map(|server| SharedString::from(m.tool_servers.shown(server).to_string()));
        let mut directed = None;
        let (reply, subagent, names, proposal) = match block {
            // Finding reads every result. Drawing a closed group only needs its name and server.
            ContentBlock::Call { .. } if matches!(group, Some((_, false))) => (Reply::Nothing, None, None, None),
            ContentBlock::Call { id, .. } => {
                let recorded = Recorded::of(block);
                let reply = Reply::to(log, m, seq, id, &key);
                let target = recorded.and_then(|call| call.directed(reply.result().and_then(Answer::success)));
                directed = match target {
                    Some((subject, action)) => {
                        m.live_chip(seq, &subject).map(|chip| Directed { chip, kind: DirectedKind::Action(action) })
                    }
                    None => m.starts.get(id).cloned(),
                };
                let hands_off = recorded.is_some_and(|call| call.hands_off());
                let subagent = hands_off.then(|| Subagent::read(log, m, seq, id, open, opening));
                let names = recorded.and_then(|call| Names::read(m, call));
                (reply, subagent, names, m.proposals.get(id).cloned())
            }
            ContentBlock::CallResult { .. } if !with_call => (Reply::of(block, m, seq, &key), None, None, None),
            ContentBlock::CallResult { .. }
            | ContentBlock::Text { .. }
            | ContentBlock::Thinking { .. }
            | ContentBlock::Image { .. }
            | ContentBlock::Unknown => (Reply::Nothing, None, None, None),
        };
        Self {
            key,
            group,
            fold,
            open,
            reply,
            subagent,
            names,
            server,
            proposal,
            directed,
            with_call,
            unheard_from: None,
        }
    }
}

/// The call's seq, if it's close enough before the result to have found it, as [`BlockAround`] says.
pub(crate) fn drawn_with_its_call(log: &SessionLog, seq: Seq, tool_use_id: &ToolUseId) -> Option<Seq> {
    nearby::call_before(log, seq, tool_use_id, NEAR)
}

/// Drawn as a call's line once it's no longer waiting, rather than as a card.
pub(in super::super) fn asks_questions(body: &EventBody) -> bool {
    Approval::of(body).is_some_and(|approval| approval.questions().is_some())
}

/// Whether `body` resolves an approval with a denial, or with a plan the agent is to keep planning, which says so as a
/// denial does.
pub(in super::super) fn denied(body: &EventBody) -> bool {
    let EventBody::ApprovalResolved { decision: Some(decision), .. } = body else { return false };
    matches!(**decision, Decision::Deny { .. } | Decision::KeepPlanning { .. })
}

pub(crate) fn blocks_of(body: &EventBody) -> &[ContentBlock] {
    if let EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } = body { blocks } else { &[] }
}

/// One the agent wrote keeps the key it had while it streamed.
pub(in super::super) fn block_key(seq: Seq, body: &EventBody, position: usize) -> ItemKey {
    if let EventBody::Assistant { message_id, first_index, .. } = body {
        return ItemKey::recorded_block(seq, position, message_id.as_ref(), *first_index);
    }
    ItemKey::Event(seq, position)
}
