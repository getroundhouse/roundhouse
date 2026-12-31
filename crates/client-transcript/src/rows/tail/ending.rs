use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use client_core::tool_servers::ToolServerNames;
use client_core::transcript_log::{End, Recorded};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, Window, div,
};
use look::{LineText, Moving, Signal, Work};
use protocol::model::{MessageId, QueuedPrompt, ReplyHeard};
use protocol::tail::{BlockKind, Retrying, Tail};

use super::super::around::{Around, Heard};
use super::super::line::{SIZE, still_icon};
use super::super::prompt::{Prompt, prompt_bubble};
use super::super::{Shared, empty, from_blocks, render_item, row, thinking, turn_times};
use super::background;
use crate::attachments::Carried;
use crate::find::{FindLook, Part};
use crate::folds::{Fold, Folds};
use crate::item_key::ItemKey;
use crate::texts::{Draws, Of, Style, TextAt, Written};
use crate::transcript::{AtWork, Model, SetupInChat};
use crate::{attachments, find};

pub(in super::super) struct EndOfChat<'a> {
    pub(in super::super) tail: &'a Tail,
    pub(in super::super) waiting: &'a [Waiting<'a>],
    pub(in super::super) at_work: &'a AtWork,
    /// What's open and closed, which says how a thought still being written shows, and which lines for several
    /// background tasks have theirs under them.
    pub(in super::super) folds: &'a Folds,
    /// What of each reply was heard, which dims what of one still being written wasn't.
    pub(in super::super) heard: &'a HashMap<MessageId, Arc<ReplyHeard>>,
    pub(in super::super) tool_servers: &'a ToolServerNames,
}

/// Drawn after what the agent is still writing, as it will be once it's read.
#[expect(clippy::large_enum_variant, reason = "made for one frame's tail and drawn straight away, as a row is")]
pub(in super::super) enum Waiting<'a> {
    Recorded(Recorded<'a>, Around<'a>),
    /// With the files it carries, whose images are already here.
    Sending(&'a QueuedPrompt, Vec<Carried>),
}

/// Oldest first: those recorded, then those on their way.
pub(in super::super) fn waiting<'a>(end: &End<'a>, m: &Model) -> Vec<Waiting<'a>> {
    let speaking = end.tail.speaking.as_ref();
    let recorded = end.waiting.iter().map(|&prompt| Waiting::Recorded(prompt, Around::read(speaking, m, prompt)));
    let sending = end.sending.iter().map(|sent| Waiting::Sending(sent, attachments::carried(m, &sent.prompt.files)));
    recorded.chain(sending).collect()
}

/// A call shows once it's recorded, since until then it isn't running, and the working line says the agent is at work.
pub(in super::super) fn render_tail(
    end: &EndOfChat,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let EndOfChat { tail, waiting, at_work, folds, heard, tool_servers } = *end;
    let (written, placed) = still_writing(tail, heard, shared, folds, window, cx);
    let mut after: Vec<AnyElement> = Vec::new();
    let setup = shared.setup.as_ref().filter(|s| s.row == shared.tail);
    if let Some(setup) = setup {
        after.push(setup.controls().moving(&shared.moving).into_any_element());
    }
    if at_work.working && !setup.is_some_and(SetupInChat::running) {
        let line = working_line(at_work.turn_started_at_ms, tail, shared, window, cx);
        after.push(line.into_any_element());
    }
    // Left going by a turn, or started during one.
    after.extend(background::lines(&at_work.background, folds, tool_servers, shared, window, cx));
    if waiting.is_empty() {
        if written.is_empty() && after.is_empty() {
            return empty();
        }
        return row().children(written).children(after).into_any_element();
    }
    // Each prompt is its own row, as it will be once it's read, between what the agent is writing and the working line,
    // which stays the chat's last.
    // Find in chat skips the tail. A palette jump can point to a specific waiting prompt.
    let idle = FindLook::default();
    let find = if find.only_here { find } else { &idle };
    let prompts = (placed..)
        .zip(waiting)
        .map(|(n, prompt)| waiting_prompt(prompt, TextAt::at_the_end(n), shared, find, window, cx));
    v_flex()
        .w_full()
        .when(!written.is_empty(), |d| d.child(row().children(written)))
        .children(prompts)
        .when(!after.is_empty(), |d| d.child(row().children(after)))
        .into_any_element()
}

/// Each is known as it will be once it's recorded, and the agent's own text is dimmed where it wasn't heard, since the
/// device can read a reply as it's written. The hub sends the chat's tail with only what the agent is writing, and the
/// tab's with only what its subagent is.
fn still_writing(
    tail: &Tail,
    heard: &HashMap<MessageId, Arc<ReplyHeard>>,
    shared: &Shared,
    folds: &Folds,
    window: &Window,
    cx: &App,
) -> (Vec<AnyElement>, usize) {
    let (mut out, mut placed) = (Vec::new(), 0);
    for message in &tail.messages {
        let recorded = heard.get(&message.message_id).map(Arc::as_ref);
        let read_out =
            Heard::of(&message.message_id, tail.speaking.as_ref(), recorded).filter(|_| message.subagent.is_none());
        for block in &message.blocks {
            let key = ItemKey::Block(message.message_id.clone(), block.index);
            let mut drawn = |part, dimmed_from, draws| {
                let (element, at) = (find::view_id(&(key.clone(), part)), TextAt::at_the_end(placed));
                placed += 1;
                let written = Written::unfound(at, element, &block.text);
                from_blocks(&Written { style: Style::for_part(part), dimmed_from, ..written }, draws, shared)
            };
            match block.kind {
                BlockKind::Text => {
                    let unheard_from = read_out.and_then(|heard| heard.unheard_from(block.index, &block.text));
                    out.push(drawn(Part::Text, unheard_from, shared.agent_text(Of::Tail)));
                }
                BlockKind::Thinking => {
                    let fold = Fold::thinking(block.thinking_form);
                    let open = folds.is_open(&key, fold);
                    out.push(if fold == Fold::Highlights {
                        thinking::highlight(key.clone(), &block.text, open, shared, window, cx).into_any_element()
                    } else {
                        thought(still_thinking(&block.text, open), window, cx).into_any_element()
                    });
                    if open && !block.text.is_empty() {
                        let thought_drawn = drawn(Part::Thinking, None, Draws::default());
                        out.push(thinking::text(&key, thought_drawn, cx).into_any_element());
                    }
                }
                BlockKind::ToolUse | BlockKind::Unknown => {}
            }
        }
    }
    (out, placed)
}

/// Drawn as it will be once it's read, faint until then.
fn waiting_prompt(
    prompt: &Waiting,
    at: TextAt,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    match prompt {
        Waiting::Recorded(prompt, around) => render_item(*prompt, around, at, shared, find, window, cx),
        Waiting::Sending(sent, carried) => {
            let key = ItemKey::Prompt(sent.client_msg_id.clone());
            let text = Prompt { text: &sent.prompt.text, spoken: sent.prompt.spoken, find, at, sent_by: None };
            prompt_bubble(&key, text, carried, None, shared, window, cx)
        }
    }
}

/// A line at the tail, as tall as a call's, so nothing jumps when what's above it is recorded.
pub(super) fn tail_line(window: &Window, cx: &App) -> Div {
    div().flex().items_center().gap(look::Space::Small).h(SIZE.height(window)).text_color(look::colors(cx).text_muted)
}

/// The working line under it has the mark that says the agent is at work.
fn thought(text: String, window: &Window, cx: &App) -> Div {
    tail_line(window, cx).child(still_icon(thinking::ICON, window, cx)).child(clipped(text))
}

pub(super) fn clipped(text: String) -> Div {
    div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text)
}

/// The line saying the agent is at work, with how long it's been at it in the code font, so the digits stay put. While
/// the agent compacts, it says how much of the summary it has written, since that's the only sign a compaction is
/// getting on.
fn working_line(
    started_at_ms: Option<i64>,
    tail: &Tail,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let so_far = started_at_ms.map(|started| {
        let elapsed = look::now_ms(cx) - started;
        // The hub's clock can be a little ahead of this one.
        turn_times::so_far(Duration::from_millis(u64::try_from(elapsed).unwrap_or(0)))
    });
    let mark = shared.moving.room(Moving::Mark(Signal::Working, Work::NoPr));
    working_line_of(mark, so_far, doing(tail), &shared.line_text, window, cx)
}

/// The working line, from what it shows: the mark, how long the agent has been at it, and what it's doing.
pub(crate) fn working_line_of(
    mark: impl IntoElement,
    so_far: Option<String>,
    doing: Option<String>,
    line_text: &LineText,
    window: &Window,
    cx: &App,
) -> AnyElement {
    tail_line(window, cx)
        .id("working-line")
        .child(mark)
        .children(so_far.map(|so_far| line_text.code.set(div().flex_none().child(so_far))))
        // Cut off where the line ends, rather than running past the pane.
        .children(doing.map(|doing| line_text.body.set(clipped(doing).min_w_0())))
        .test_support()
        .into_any_element()
}

fn doing(tail: &Tail) -> Option<String> {
    if let Some(retrying) = &tail.retrying {
        return Some(trying_again(retrying));
    }
    tail.compacting.as_ref().map(|compacting| {
        // Counted as tokens are, since it's said beside them.
        let written = compacting.written_chars.filter(|chars| *chars > 0);
        let written = written.map(|chars| format!(" · {} characters written", written_counts::shortened(chars)));
        format!("Compacting the conversation{}", written.unwrap_or_default())
    })
}

/// The line for a request being tried again, saying which try, of how many when the agent says, and the status the last
/// failed with, when it got one.
fn trying_again(retrying: &Retrying) -> String {
    let which = match retrying.of {
        Some(of) => format!(" · {} of {of}", retrying.attempt),
        None => format!(" · try {}", retrying.attempt),
    };
    let status = retrying.status.map_or_else(String::new, |status| format!(" · {status}"));
    format!("Trying the request again{which}{status}")
}

/// What the line of a thought still being written says. Closed, it goes on to the thought's newest line, since nothing
/// under it shows the thought.
fn still_thinking(thought: &str, open: bool) -> String {
    if open { "Thinking…".to_string() } else { format!("Thinking… {}", last_line(thought)) }
}

fn last_line(text: &str) -> String {
    let line = text.lines().last().unwrap_or("");
    line.chars().rev().take(120).collect::<Vec<_>>().into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::still_thinking;

    #[test]
    fn a_thought_still_being_written_says_it_s_thinking_and_closed_its_newest_line() {
        let so_far = "The junction comes before the sidings.\nThen each lever frame";

        assert_eq!(still_thinking(so_far, true), "Thinking…", "opened, the thought is under the line");
        assert_eq!(still_thinking(so_far, false), "Thinking… Then each lever frame");
    }
}
