use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use client_core::follows::{Subject, words};
use client_core::records::Snapshot;
use client_core::session_log::{PromptState, SessionLog};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, Div, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, Pixels, Role, ScrollEvent, StatefulInteractiveElement, Styled, TestSupportExt as _, WeakEntity,
    Window, canvas, deferred, div, px,
};
use hover::{Hover, Part, Showing};
use look::{InRegion as _, LineText, Region};
use protocol::model::{CompactionLine, PromptFrom, PromptLine, Proposal, ProposalId, Rev, RevisionNumber, Seq};

use super::super::Transcript;
use super::steps::Step;
use super::{hover, list};
use crate::list::Reading;

/// A chat with more shows those around the prompt being read, and fades a tick at an end that has more past it.
pub(super) const MOST_TICKS: usize = 16;
/// How far apart the ticks are, which is also how tall each is to the pointer.
const TICK_PITCH: Pixels = px(12.0);
/// How many ticks' room the outline takes at least, so one or two are as easy to rest on as three.
const FEWEST_TICKS_TALL: f32 = 3.0;
/// Narrow enough to fit between the scrollbar and the rows, which are inset 28px from the pane's edge, so a prompt at
/// the right of the column has a gap beside its ticks.
const TICK_WIDTH: Pixels = px(12.0);
const TICK_HEIGHT: Pixels = px(3.0);
/// A different shape from a tick's, so it reads as neither a prompt nor a gap.
const DOT: Pixels = px(4.0);
const FADED: f32 = 0.35;
/// Clear by a pixel of the scrollbar's thumb, which reaches 12px in while it's dragged.
const RIGHT: Pixels = px(13.0);
const TOP: look::Space = look::Space::XLarge;
/// How far above the ticks the list starts, so its first row starts level with them.
const LIST_ABOVE: Pixels = px(4.0);
/// Over the rows and the composer, as a menu is.
const PRIORITY: usize = 1;

/// A prompt's or a compaction's line in the outline, which the log says, since the chat's rows go by the agent's own
/// events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) kind: Kind,
    pub(super) row: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Counting from 1. Compactions aren't counted, nor is what the hub told the agent.
    Prompt {
        line: PromptLine,
        number: usize,
    },
    /// A prompt the hub wrote to tell the agent the person's answer to a proposal, or news of a follow, which the chat
    /// draws as a line with `icon`.
    Told {
        line: PromptLine,
        icon: IconName,
        said: String,
    },
    Compaction(CompactionLine),
}

/// `Answered`, or `Replied` for another round, and the proposal's title once its record has come.
fn answered(proposal: Option<&Proposal>, revision: RevisionNumber) -> String {
    let line = crate::proposal_response_line(proposal, revision);
    match line.title {
        Some(title) => format!("{} {title}", line.verb),
        None => "Answered a proposal".to_string(),
    }
}

impl Line {
    pub(super) fn seq(&self) -> Seq {
        match &self.kind {
            Kind::Prompt { line, .. } | Kind::Told { line, .. } => line.seq(),
            Kind::Compaction(line) => line.seq,
        }
    }

    pub(super) fn is_prompt(&self) -> bool {
        matches!(self.kind, Kind::Prompt { .. })
    }

    pub(super) fn prompt(&self) -> Option<&PromptLine> {
        match &self.kind {
            Kind::Prompt { line, .. } => Some(line),
            Kind::Told { .. } | Kind::Compaction(_) => None,
        }
    }
}

/// A frame reads them once, so the ticks and the list agree, and copies them only when the log's have changed.
#[derive(Default)]
pub(in super::super) struct Outline {
    pub(super) changes: u64,
    names: Vec<Subject>,
    renamed: bool,
    /// How many proposals there were and the newest revision, as of the last read, so an answer's line takes its
    /// proposal's title, and what was said to it, once its record has them.
    pub(super) proposals: (usize, Option<Rev>),
    pub(super) lines: Rc<[Line]>,
    pub(super) rows: list::Rows,
}

impl Outline {
    pub(in super::super) fn names_changed(&mut self, before: &Snapshot, now: &Snapshot) -> bool {
        self.renamed |= self.names.iter().any(|subject| subject.live_name(before) != subject.live_name(now));
        self.renamed
    }

    pub(super) fn read(
        &mut self,
        log: &SessionLog,
        proposals: &HashMap<ProposalId, Arc<Proposal>>,
        records: &Snapshot,
    ) -> Rc<[Line]> {
        let changed = {
            let known = (proposals.len(), proposals.values().map(|proposal| proposal.rev).max());
            let changed = self.renamed || log.outline_changes() != self.changes || known != self.proposals;
            if changed {
                self.names.clear();
                self.renamed = false;
                let mut number = 0;
                let prompts = log.prompt_lines().filter_map(|line| {
                    let told = |icon, said| Kind::Told { line: line.clone(), icon, said };
                    let kind = match line.author() {
                        PromptFrom::QuestionReply { .. } => {
                            if log.prompt_state(line.seq()) == PromptState::Dropped {
                                return None;
                            }
                            told(IconName::MessageCircleQuestionMark, "Answered".into())
                        }
                        PromptFrom::ProposalResponse { proposal, revision, .. } => {
                            told(crate::PROPOSAL_ICON, answered(proposals.get(proposal).map(Arc::as_ref), *revision))
                        }
                        PromptFrom::Follow { news, .. } => {
                            let said = match words(news) {
                                Some(words) => {
                                    let said = words.in_a_line(records);
                                    if words.subject.is_live() {
                                        self.names.push(words.subject);
                                    }
                                    said
                                }
                                None => line.text().trim().to_string(),
                            };
                            told(crate::follow_news_icon(news), said)
                        }
                        PromptFrom::FreshContext => told(IconName::RotateCw, crate::rows::RESTARTED.into()),
                        PromptFrom::Person | PromptFrom::Session { .. } | PromptFrom::Unknown => {
                            number += 1;
                            Kind::Prompt { line: line.clone(), number }
                        }
                    };
                    Some(Line { row: log.prompt_row(line), kind })
                });
                let compactions = log
                    .compaction_lines()
                    .map(|line| Line { row: log.compaction_row(line), kind: Kind::Compaction(line.clone()) });
                let mut lines: Vec<Line> = prompts.chain(compactions).collect();
                // Stable, so a compaction a hub without places puts in a prompt's row stays after it.
                lines.sort_by_key(|line| line.row);
                self.lines = lines.into();
                self.changes = log.outline_changes();
                self.proposals = known;
            }
            changed
        };
        if changed {
            self.rows.follow(&self.lines);
        }
        self.lines.clone()
    }
}

/// The one being read is never at a faded end, since the ticks shown are around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tick {
    BeingRead,
    Faded,
    Plain,
}

#[derive(Clone)]
pub(super) struct Jumps {
    pub(super) hover: Entity<Hover>,
    pub(super) transcript: WeakEntity<Transcript>,
}

impl Jumps {
    pub(super) fn to(&self, seq: Seq) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let Jumps { hover, transcript } = self.clone();
        move |_, _, cx| {
            hover.update(cx, Hover::jumped);
            let _ = transcript.update(cx, |transcript, cx| transcript.jump(Step::To(seq), cx));
        }
    }
}

impl Transcript {
    pub(super) fn outline_lines(&mut self) -> Rc<[Line]> {
        if !self.log.outline_ready() {
            return Rc::default();
        }
        let m = self.model.borrow();
        self.outline.read(&self.log, &m.proposals_by_id, &m.records)
    }

    /// One prompt is enough, since a long turn takes it far above the screen, and the list is the way back up to it.
    /// Compactions with no prompt aren't, since one is never the prompt being read.
    pub(in super::super) fn with_outline(
        &mut self,
        chat: AnyElement,
        line_text: LineText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let around = div().relative().size_full();
        let lines = self.outline_lines();
        if !lines.iter().any(Line::is_prompt) {
            return around.child(chat);
        }
        let at = being_read(&lines, self.list.reading());
        let hover = window.use_keyed_state("outline", cx, |_, _| Hover::default());
        let showing = hover.update(cx, |hover, _| hover.frame());
        if showing == Showing::Opened {
            self.outline.rows.open_at(at);
        }
        let ticks = ticks(&lines, at, &hover, window, cx);
        let list = (showing != Showing::Closed).then(|| {
            let on_hover = window.listener_for(&hover, |h: &mut Hover, hovered: &bool, _, cx| {
                h.hovered(Part::List, *hovered, cx);
            });
            let jumps = Jumps { hover: hover.clone(), transcript: cx.weak_entity() };
            let list = list::draw(lines, at, &self.outline.rows, jumps, on_hover, line_text, cx);
            // Over the ticks, which it hides while it's open, with its right edge on theirs.
            let over = div().absolute().top(-LIST_ABOVE).right_0().child(list);
            deferred(over).with_priority(PRIORITY)
        });
        around
            .child(tells_the_outline_of_the_wheel(&hover))
            .child(chat)
            .child(div().absolute().top(TOP).right(RIGHT).child(ticks).children(list))
    }
}

/// The chat takes the wheel before anything drawn over it hears it, and GPUI offers it first to what was drawn first,
/// so this is drawn before the chat, and draws nothing.
fn tells_the_outline_of_the_wheel(hover: &Entity<Hover>) -> AnyElement {
    let hover = hover.clone();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    hover.update(cx, Hover::wheeled);
                }
            });
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

/// They take the pointer from what's under them, but let the wheel through to the chat. They're drawn while the list is
/// open too, under it, so they hear the pointer leave.
fn ticks(lines: &[Line], at: usize, hover: &Entity<Hover>, window: &mut Window, cx: &App) -> AnyElement {
    let shown = shown(lines.len(), at);
    let prompts = lines.iter().filter(|line| line.is_prompt()).count();
    let ticks: Vec<AnyElement> =
        shown.clone().map(|ix| tick(&lines[ix], prompts, look(ix, at, &shown, lines.len()), cx)).collect();
    div()
        .region(Region::Outline)
        .role(Role::ListBox)
        .aria_label("Prompts")
        .w(TICK_WIDTH)
        .min_h(TICK_PITCH * FEWEST_TICKS_TALL)
        .block_mouse_except_scroll()
        .on_hover(window.listener_for(hover, |h: &mut Hover, hovered: &bool, _, cx| {
            h.hovered(Part::Ticks, *hovered, cx);
        }))
        .on_mouse_move(window.listener_for(hover, |h: &mut Hover, _, _, cx| h.moved_over_ticks(cx)))
        .children(ticks)
        .into_any_element()
}

pub(super) fn look(ix: usize, at: usize, shown: &Range<usize>, count: usize) -> Tick {
    if ix == at {
        Tick::BeingRead
    } else if (ix == shown.start && ix > 0) || (ix + 1 == shown.end && shown.end < count) {
        Tick::Faded
    } else {
        Tick::Plain
    }
}

fn tick(line: &Line, prompts: usize, look: Tick, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let color = if look == Tick::BeingRead { colors.text } else { colors.text_faint };
    let (id, label, mark) = match &line.kind {
        Kind::Prompt { number, .. } => {
            let tick = div().w_full().h(TICK_HEIGHT);
            ("outline-tick", format!("Prompt {number} of {prompts}"), tick)
        }
        Kind::Compaction(compaction) => {
            ("outline-dot", crate::rows::compaction::who(compaction.by).to_string(), div().size(DOT))
        }
        Kind::Told { said, .. } => ("outline-dot", said.clone(), div().size(DOT)),
    };
    div()
        .id(ElementId::Name(format!("{id}/{}", line.row).into()))
        .role(Role::ListBoxOption)
        .aria_label(label)
        .aria_selected(look == Tick::BeingRead)
        .h(TICK_PITCH)
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(mark.rounded_full().bg(color).when(look == Tick::Faded, |d| d.opacity(FADED)))
        .test_support()
        .into_any_element()
}

/// The last one at or above the bottom row, or before any has reached it, the first. At the end of the chat, it's the
/// last prompt. A compaction is never the one being read.
pub(super) fn being_read(lines: &[Line], reading: Reading) -> usize {
    let reached = match reading {
        Reading::Kept(bottom) | Reading::Scrolled(bottom) => lines.partition_point(|line| line.row <= bottom),
        Reading::End => lines.len(),
    };
    lines[..reached].iter().rposition(Line::is_prompt).or_else(|| lines.iter().position(Line::is_prompt)).unwrap_or(0)
}

/// All of them if they fit, and otherwise as many as fit, around the prompt being read.
pub(super) fn shown(count: usize, at: usize) -> Range<usize> {
    if count <= MOST_TICKS {
        return 0..count;
    }
    let start = at.saturating_sub(MOST_TICKS / 2).min(count - MOST_TICKS);
    start..start + MOST_TICKS
}
