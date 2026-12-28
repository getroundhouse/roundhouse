use std::sync::Arc;

use client_core::records::{Snapshot, subagent_named};
use client_core::tool_servers::ToolServerNames;
use client_ui::LiveChip;
use gpui_kit::{Context, SharedString};
use protocol::model::{AgentDescription, Seq, Session, Subagent};

use super::at_work::{AtWork, tick};
use super::{Transcript, TranscriptEvent};
use crate::rows::{Opens, said_in_report};
use crate::task_lines;
use crate::texts::Of;

impl Transcript {
    /// Draws every row again if either changed, which only a new connection does.
    pub fn set_agent(&mut self, agent: Option<&AgentDescription>, cx: &mut Context<Self>) {
        let named = agent.map(|agent| SharedString::from(agent.name.clone()));
        let claims = agent.map(|agent| agent.capabilities.clone());
        let changed = {
            let mut m = self.model.borrow_mut();
            let renamed = std::mem::replace(&mut m.agent, named) != m.agent;
            let claims_changed = std::mem::replace(&mut m.kind_claims, claims) != m.kind_claims;
            renamed || claims_changed
        };
        if changed {
            self.list.all_out_of_date();
            cx.notify();
        }
    }

    /// Each is taken only if it changed, so a client can call this whenever its records do. The subagent tab's
    /// transcript takes whether it's at work from its subagent's record, and what that has in the background from the
    /// chat's.
    pub fn records_changed(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        self.caught_up_again(cx);
        let id = self.session_id.clone();
        let session = records.session(&id);
        if self.model.borrow().alone.is_none()
            && let Some(session) = session
        {
            self.set_session(records, session, cx);
            self.sync_questions(records, session, cx);
        }
        self.set_subagents(records.subagents(&id), cx);
        self.follow_the_subagent(session, cx);
        self.set_proposals(records.proposals(&id), cx);
        self.set_replies_heard(records.replies_heard(&id), cx);
        self.set_tool_servers(&records.tool_server_names(&id), cx);
        self.set_chips(records, cx);
        self.set_starts(records, cx);
        self.references.links.records_changed(records, cx);
        if let Some(panel) = self.question() {
            panel.read(cx).links.clone().records_changed(records, cx);
        }
    }

    fn set_chips(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let (changed, worktree_changed): (Vec<Seq>, bool) = {
            let mut m = self.model.borrow_mut();
            if self.outline.names_changed(&m.records, records) {
                cx.notify();
            }
            let worktree_changed = m.records.workspace(&self.workspace_id).and_then(|w| w.path.as_deref())
                != records.workspace(&self.workspace_id).and_then(|w| w.path.as_deref());
            m.records = records.clone();
            let mut drawn = m.chips_drawn.borrow_mut();
            let mut changed = Vec::new();
            for ((seq, subject), chip) in drawn.iter_mut() {
                let now = LiveChip::of_subject(records, subject);
                if now != *chip {
                    *chip = now;
                    changed.push(*seq);
                }
            }
            (changed, worktree_changed)
        };
        if worktree_changed {
            self.list.all_out_of_date();
            cx.notify();
        } else {
            for seq in changed {
                self.remeasure(seq, cx);
            }
        }
    }

    /// Takes the tool servers' names if they changed, which only adding, renaming or removing one does, and the agent
    /// saying which it has.
    fn set_tool_servers(&mut self, names: &ToolServerNames, cx: &mut Context<Self>) {
        if self.model.borrow().tool_servers == *names {
            return;
        }
        self.model.borrow_mut().tool_servers.clone_from(names);
        // What's asked in the composer's place names the server its tool is from.
        self.tell_the_panel(cx);
        self.list.all_out_of_date();
        cx.notify();
    }

    pub fn set_session(&mut self, records: &Snapshot, session: &Session, cx: &mut Context<Self>) {
        self.set_agent(records.agents().of(session.agent), cx);
        // What the run claims, which rows are drawn by, changes as a run starts.
        if self.model.borrow().claims != session.agent_capabilities {
            self.model.borrow_mut().claims.clone_from(&session.agent_capabilities);
            self.list.all_out_of_date();
            cx.notify();
        }
        self.follow_approvals(session, cx);
        self.follow_question(cx);
        let at_work = AtWork::of(records, session);
        let replies = {
            let mut m = self.model.borrow_mut();
            if m.at_work == at_work {
                return;
            }
            if m.at_work.working != at_work.working || m.at_work.cache != at_work.cache {
                self.ticking = tick(&at_work, cx);
            }
            // The newest turn's line and card say what the cache holds, and an older one's say nothing of it.
            let replies = [m.at_work.reply_seq, at_work.reply_seq];
            task_lines::forget_gone(&at_work.background, &mut m.folds);
            m.at_work = at_work;
            replies
        };
        for reply in replies {
            self.redraw_reply(reply);
        }
        self.follow_retry();
        // The rest is drawn in the last row, with the streaming tail.
        self.redraw_end();
        cx.notify();
    }

    /// Puts the last row out of date, which draws the chat's end.
    pub(super) fn redraw_end(&self) {
        let rows = self.list.row_count();
        self.list.out_of_date(rows.saturating_sub(1)..rows);
    }

    /// Puts the row of `reply` out of date, if it's loaded. One that isn't loaded isn't drawn either.
    pub(super) fn redraw_reply(&self, reply: Seq) {
        if let Some(row) = self.log.row_of(reply) {
            self.list.out_of_date(row..row + 1);
        }
    }

    /// Retry makes a card taller. The record, the chat's prompts and what's sent from here each change it, and the
    /// first two arrive apart in either order, so it's followed as each changes rather than as a card is drawn.
    pub(super) fn follow_retry(&self) {
        if self.read_only {
            return;
        }
        let mut m = self.model.borrow_mut();
        let now = m.at_work.retry_at(&self.log).filter(|seq| Some(*seq) != m.retrying_fresh);
        let before = std::mem::replace(&mut m.retry_at, now);
        drop(m);
        if before == now {
            return;
        }
        let rows: Vec<usize> = [before, now].into_iter().flatten().filter_map(|seq| self.log.row_of(seq)).collect();
        for row in rows {
            self.list.out_of_date(row..row + 1);
        }
    }

    /// Named `title` until its record comes.
    pub(crate) fn open_subagent(&self, opens: &Opens, title: String, cx: &mut Context<Self>) {
        let subagent = match opens {
            Opens::Subagent(subagent) => subagent.clone(),
            Opens::StartedBy(call) => self.model.borrow().subagents.subagent_started_by(call),
        };
        cx.emit(TranscriptEvent::OpenSubagent { subagent, title });
    }

    /// A copy that's shared already is the one held.
    fn set_subagents(&mut self, subagents: &[Arc<Subagent>], cx: &mut Context<Self>) {
        let (rows, shown) = {
            let mut m = self.model.borrow_mut();
            // A tab opened on the subagent a call started, before its record came, names it by that call, and the hub
            // follows it by the ID its agent gives it once the agent says it started. Its record names it so.
            let named =
                m.alone.as_ref().and_then(|alone| subagent_named(subagents, alone)).map(|named| named.id.clone());
            if named.is_some() {
                m.alone = named;
            }
            let held = |subagent: &Arc<Subagent>| {
                m.subagents.get(&subagent.id).is_some_and(|held| Arc::ptr_eq(held, subagent))
            };
            let changed: Vec<&Arc<Subagent>> = subagents.iter().filter(|subagent| !held(subagent)).collect();
            if changed.is_empty() {
                return;
            }
            let drawn = m.subagent_rows.borrow();
            let rows: Vec<_> = changed.iter().filter_map(|subagent| drawn.get(&subagent.call).copied()).collect();
            drop(drawn);
            let shown = changed.iter().any(|subagent| m.alone.as_ref() == Some(&subagent.id));
            let before = said_in_report(&m).to_vec();
            for subagent in changed {
                if let Some(seq) = m.subagent_rows.borrow().get(&subagent.call)
                    && let Some(previous) = m.subagents.get(&subagent.id)
                {
                    m.outputs.changed(*seq, previous, subagent);
                }
                m.subagents.insert(Arc::clone(subagent));
            }
            // Words the report says go from their rows, and come back if the subagent starts again.
            (rows.into_iter().chain(before).chain(said_in_report(&m).iter().copied()).collect::<Vec<_>>(), shown)
        };
        for seq in rows {
            self.remeasure(seq, cx);
        }
        // What's asked in the composer's place names the subagent that asks, by its record.
        self.tell_the_panel(cx);
        // The tab draws what its subagent was asked above its first row, and its report in its last.
        if shown {
            let tail = self.list.row_count().saturating_sub(1);
            for row in [Of::Head, Of::Foot].into_iter().filter_map(|of| crate::rows::list_row_of(of, tail)) {
                self.list.out_of_date(row..row + 1);
            }
        }
        cx.notify();
    }

    fn follow_the_subagent(&mut self, session: Option<&Session>, cx: &mut Context<Self>) {
        {
            let mut m = self.model.borrow_mut();
            let Some(subagent) = m.alone.as_ref().and_then(|alone| m.subagents.get(alone)) else { return };
            let at_work = AtWork::of_subagent(subagent, session);
            if m.at_work == at_work {
                return;
            }
            if m.at_work.working != at_work.working {
                self.ticking = tick(&at_work, cx);
            }
            task_lines::forget_gone(&at_work.background, &mut m.folds);
            m.at_work = at_work;
        }
        self.redraw_end();
        cx.notify();
    }
}
