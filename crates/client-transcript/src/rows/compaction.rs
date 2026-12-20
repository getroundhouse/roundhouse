use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Role, StatefulInteractiveElement as _,
    Styled, TestSupportExt as _, Window, div, px, relative,
};
use look::{Hand as _, IconSizing as _, Shaped as _, Typeset as _};
use protocol::event::{CompactedBy, CompactionOutcome, EventBody};
use protocol::model::Seq;

use super::around::Around;
use super::{RULE_ICON, Shared, colored_line, row, rule_across, rule_middle, turn_times};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::scroll_area::ScrollArea;
use crate::texts::{TextAt, Written};

/// Marks a compaction wherever one shows: its rule, its row in the outline, and the queue.
pub const ICON: IconName = IconName::FoldVertical;

/// About fifteen of its lines, a little more than a tool's output, so a long one doesn't push the rest of the chat out
/// of sight.
const SUMMARY_HEIGHT: f32 = 320.0;

struct Compacted<'a> {
    seq: Seq,
    by: CompactedBy,
    before_tokens: Option<u64>,
    after_tokens: Option<u64>,
    took_ms: Option<u64>,
    summary: Option<&'a str>,
    open: bool,
    keeping: Option<&'a str>,
}

impl Compacted<'_> {
    /// With `to` between the token counts and `between` between the parts.
    fn said(&self, to: &str, between: &str) -> String {
        let freed = freed(self.before_tokens, self.after_tokens, to);
        let took = self.took_ms.map(|ms| turn_times::took(Duration::from_millis(ms)));
        [Some(who(self.by).to_string()), freed, took].into_iter().flatten().collect::<Vec<_>>().join(between)
    }
}

pub(crate) fn who(by: CompactedBy) -> &'static str {
    match by {
        CompactedBy::Agent => "Compacted automatically",
        CompactedBy::Asked | CompactedBy::Unknown => "Compacted",
    }
}

/// `None` unless the agent said both.
pub(crate) fn freed(before_tokens: Option<u64>, after_tokens: Option<u64>, to: &str) -> Option<String> {
    let (before, after) = before_tokens.zip(after_tokens)?;
    Some(format!("{} {to} {} tokens", written_counts::shortened(before), written_counts::shortened(after)))
}

fn line(compacted: &Compacted, shared: &Shared, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let key = ItemKey::Event(compacted.seq, 0);
    let (open, seq) = (compacted.open, compacted.seq);
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
    // Only a summary makes it something to open.
    let opens = compacted.summary.is_some();
    let middle = rule_middle(key.element("compaction"), window, cx)
        .role(if opens { Role::Button } else { Role::Label })
        // In words, since a screen reader would read the arrow out as one.
        .aria_label(compacted.said("to", ", "))
        .corners(look::Corner::Control)
        .child(Icon::new(ICON).sized(RULE_ICON, window))
        .child(compacted.said("→", " · "))
        .when(opens, |d| {
            let (this, key) = (shared.this.clone(), key.clone());
            let hover = colors.line_hover;
            let d = d.aria_expanded(open).hand().hover(move |d| d.bg(hover));
            d.child(Icon::new(chevron).sized(RULE_ICON, window)).on_click(move |_, _, cx| {
                let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), Fold::Output, !open, cx));
            })
        })
        .test_support();
    let across = rule_across(middle);
    // In the words of whoever asked, in quotes, since they needn't start with "keep".
    let keeping = compacted.keeping.map(|keeping| {
        let said =
            div().max_w(relative(0.8)).text_center().typeset(look::Type::Body, window).text_color(colors.text_muted);
        h_flex().w_full().justify_center().child(said.child(format!("“{keeping}”")))
    });
    let summary = compacted.summary.filter(|_| open).map(|summary| opened(compacted.seq, summary, shared, window, cx));
    row().pt(look::Space::Small).child(across).children(keeping).children(summary).into_any_element()
}

fn opened(seq: Seq, summary: &str, shared: &Shared, window: &Window, cx: &App) -> look::Card {
    let (colors, key) = (look::colors(cx), ItemKey::Event(seq, 0));
    // What a compaction says isn't found. A drag from it scrolls on its area, as the wheel does.
    let area = key.element("summary-scroll");
    let written = Written::unfound(TextAt::only(seq, 0), key.element("summary"), summary).in_area(area.clone());
    let text = shared.texts.draw(&shared.selection, &written, crate::texts::Draws::default());
    let text =
        div().pr(look::Space::Medium).typeset(look::Type::Body, window).text_color(colors.text_muted).child(text);
    look::card(look::CardKind::Chat, look::CardWidth::Fills)
        .under_heading(
            div()
                .typeset(look::Type::Detail, window)
                .text_color(colors.text_faint)
                .child("What the agent carries on from"),
        )
        .under_heading(ScrollArea::new(area, px(SUMMARY_HEIGHT), text, &shared.selection))
}

pub(super) fn of(
    seq: Seq,
    body: &EventBody,
    around: &Around,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let EventBody::AgentCompacted { keeping, outcome, .. } = body else {
        return super::empty();
    };
    let (by, before_tokens, after_tokens, took_ms, summary) = match outcome {
        CompactionOutcome::Compacted { by, before_tokens, after_tokens, took_ms, summary } => {
            (*by, *before_tokens, *after_tokens, *took_ms, summary.as_deref())
        }
        CompactionOutcome::Failed { error } => {
            let why = error.as_deref().map_or_default(|error| format!(" {error}"));
            return colored_line(format!("Couldn't compact the conversation.{why}"), look::colors(cx).error, window);
        }
        CompactionOutcome::Unknown => (CompactedBy::Unknown, None, None, None, None),
    };
    let compacted = Compacted {
        seq,
        by,
        before_tokens,
        after_tokens,
        took_ms,
        summary,
        open: around.open,
        keeping: keeping.as_deref(),
    };
    line(&compacted, shared, window, cx)
}
