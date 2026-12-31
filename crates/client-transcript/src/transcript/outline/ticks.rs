use std::ops::Range;
use std::rc::Rc;

use client_core::records::Snapshot;
use client_core::transcript_log::TranscriptLog;
use client_ui::LiveChip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, ParentElement, Pixels, Styled, WeakEntity, Window,
    div, px,
};
use look::{InRegion as _, LineText, Region, Space};
use protocol::model::{ChatId, Seq};

use super::super::Transcript;
use super::hover::Hover;
use super::milestones::{self, Line};
use super::position::small;
use super::rail::{self, END_HEIGHT, FEWEST_TICKS_TALL, RIGHT};
use super::steps::Step;
use super::{input, list};
use crate::list::Reading;

/// A chat with more shows those around the prompt being read, and fades a tick at an end that has more past it.
pub(super) const MOST_TICKS: usize = 13;
/// A frame reads them once, so the ticks and the list agree, and copies them only when the log's have changed.
#[derive(Default)]
pub(in super::super) struct Outline {
    pub(super) changes: u64,
    senders: Vec<ChatId>,
    pub(in super::super) chips: Option<client_core::ChipView>,
    renamed: bool,
    pub(super) lines: Rc<[Line]>,
}

impl Outline {
    pub(in super::super) fn resume(&mut self, chips: client_core::ChipView) {
        chips.show_chats(self.senders.clone());
        self.chips = Some(chips);
    }

    pub(in super::super) fn names_changed(&mut self, before: &Snapshot, now: &Snapshot) -> bool {
        self.renamed |= self.senders.iter().any(|id| LiveChip::of_chat(before, id) != LiveChip::of_chat(now, id));
        self.renamed
    }

    pub(super) fn read(&mut self, log: &TranscriptLog, records: &Snapshot) -> Rc<[Line]> {
        let changed = self.renamed || log.outline_changes() != self.changes;
        if changed {
            self.renamed = false;
            let (lines, senders) = milestones::collect(log, records);
            self.lines = lines.into();
            if let Some(chips) = &self.chips {
                chips.show_chats(senders.clone());
            }
            self.senders = senders;
            self.changes = log.outline_changes();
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
        let jumps = self.clone();
        move |_, _, cx| {
            cx.stop_propagation();
            if jumps.hover.read(cx).open {
                jumps.choose(Step::To(seq), cx);
            }
        }
    }

    pub(super) fn choose(&self, step: Step, cx: &mut App) {
        self.hover.update(cx, Hover::close);
        let _ = self.transcript.update(cx, |transcript, cx| transcript.jump(step, cx));
    }

    pub(super) fn release(&self, lines: &[Line], cx: &mut App) {
        if self.hover.update(cx, Hover::release) {
            let pos = self.hover.read(cx).pos;
            self.choose(if pos.latest { Step::End } else { Step::To(lines[pos.focus].seq()) }, cx);
        }
    }
}

impl Transcript {
    pub(super) fn complete_outline(&mut self) -> Rc<[Line]> {
        if !self.log.outline_ready() {
            return Rc::default();
        }
        self.outline_lines()
    }

    pub(super) fn outline_lines(&mut self) -> Rc<[Line]> {
        let m = self.model.borrow();
        self.outline.read(&self.log, &m.records)
    }

    /// One prompt is enough, since a long turn takes it far above the screen, and the list is the way back up to it.
    /// Compactions with no prompt aren't, since one is never the prompt being read.
    pub(in super::super) fn with_outline(
        &mut self,
        chat: AnyElement,
        line_text: LineText,
        id: ElementId,
        room_under: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let around = div().relative().size_full();
        let pane = div().region(Region::Transcript).size_full();
        let lines = self.complete_outline();
        if !lines.iter().any(Line::is_prompt) {
            return around.child(pane.child(chat).children(self.list.jump_button(id, room_under, None, window, cx)));
        }
        let reading = self.list.reading();
        let at = being_read(&lines, reading);
        let hover = window.use_keyed_state("outline", cx, Hover::new);
        let touch = look::Input::of(window) == look::Input::Touch;
        let pitch = if touch { px(24.0) } else { px(16.0) };
        let pane_bounds = self.list.viewport();
        let height = pane_bounds.size.height;
        let slots = small(lines.len().min(MOST_TICKS)).max(FEWEST_TICKS_TALL);
        let reserve = if touch { px(104.0) } else { Space::XLarge.size() + END_HEIGHT };
        let pitch = if height > px(0.0) { ((height - reserve) / slots).clamp(px(8.0), pitch) } else { pitch };
        let amount = hover.update(cx, |state, cx| state.frame(&lines, at, pitch, pane_bounds, window, cx));
        let jumps = Jumps { hover: hover.clone(), transcript: cx.weak_entity() };
        let state = hover.read(cx);
        let pos = state.pos;
        let open = state.open;
        // Centre one or two ticks in a larger target without pushing the first mark down.
        let top = Space::XLarge.size() - pitch * (slots - small(pos.slots())) / 2.0;
        let top = if height > px(0.0) { top.min(height - pitch * slots).max(px(0.0)) } else { top };
        let rail = rail::draw(lines.clone(), jumps.clone(), at, reading, touch, cx);
        let folded =
            (open || amount > 0.0).then(|| list::draw(lines, jumps, line_text, self.list.clone(), amount, open));
        let rail = div()
            .absolute()
            .when(touch, |d| d.top_0().bottom_0().right_0().flex().flex_col().justify_center())
            .when(!touch, |d| d.top(top).right(RIGHT))
            .child(rail);
        // Copy reaches past a prompt's corner into the ticks. Give it the pointer while reading.
        let (behind, above) = if touch || open { (None, Some(rail)) } else { (Some(rail), None) };
        let pull = pos.pull.map(|progress| if pos.latest { 1.0 } else { progress });
        let latest = self.list.jump_button(id, room_under, pull, window, cx);
        let (resting, pulling) = if pull.is_some() { (None, latest) } else { (latest, None) };
        around
            .child(input::wheel(hover))
            .children(behind)
            // Keep laying out the transcript, but skip painting it (including its moving marks) once folded.
            .child(
                pane.child(
                    div()
                        .size_full()
                        .opacity(1.0 - amount)
                        .when(amount >= 1.0, Styled::invisible)
                        .child(chat)
                        .children(resting),
                ),
            )
            .children(folded)
            .children(above)
            .children(pulling)
    }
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
