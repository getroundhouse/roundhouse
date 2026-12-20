//! Opened, a message shows what it said, as what the subagent was asked, then what came back.

use client_core::calls::agent::UNTITLED;
use client_core::calls::{ToSubagents, count, first_line};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window};

use super::agent::{self, Opens};
use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::around::Names;
use crate::rows::shown::Gather;
use crate::rows::written;

pub(super) fn draw(
    to: &ToSubagents,
    answer: Option<&Answer>,
    names: Option<&Names>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let mut line = heading(to, names, toggle);
    let message = message(to);
    if let Some(message) = message {
        line = line.summary(first_line(message).to_string());
    }
    let output = output(answer);
    let line = line.opens(message.is_some() || output.is_some());
    let opened = || {
        // In the order they're shown, since a call nested in another's row has its texts placed in the order they're
        // made.
        let asked = message.map(|message| {
            let text = |area| written(toggle, Text::Asked, message, Some(area), crate::texts::Draws::default());
            agent::prompt_block(toggle.key, text, &toggle.shared.selection, window, cx)
        });
        let output = output.map(|text| {
            block::frame(cx).child(block::output(toggle, Text::Output, text, look::colors(cx).text, window, cx))
        });
        (asked.is_some() || output.is_some()).then(|| {
            v_flex().mb(look::Space::Small).gap(look::Space::Small).children(asked).children(output).into_any_element()
        })
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}

#[derive(Debug, PartialEq)]
struct Said {
    title: &'static str,
    /// Such as `and 1 other`.
    others: Option<String>,
}

/// Where no record says, only what it does, such as `Wait for subagents`.
fn said(to: &ToSubagents, called: usize) -> Said {
    if called == 0 {
        return Said { title: to.title(), others: None };
    }
    let unnamed = to.subagents().len().saturating_sub(called);
    let others = (unnamed > 0).then(|| format!("and {}", count(unnamed, "other", "others")));
    Said { title: to.verb(), others }
}

pub(super) fn shown(to: &ToSubagents, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.inside(key, Fold::Output, |gather| {
        if let Some(message) = message(to) {
            gather.written(key, Text::Asked, message);
        }
        if let Some(text) = output(answer) {
            gather.plain(key, Text::Output, &block::output_text(text));
        }
    });
}

fn message<'a>(to: &ToSubagents<'a>) -> Option<&'a str> {
    if let ToSubagents::Message { message, .. } = to { Some(message) } else { None }
}

/// A failure that says nothing of what went wrong shows no more than its line.
fn output(answer: Option<&Answer>) -> Option<&str> {
    answer.and_then(Answer::text_beside_images).filter(|text| !text.trim().is_empty())
}

fn heading(to: &ToSubagents, names: Option<&Names>, toggle: &Toggle) -> CallLine {
    let called = names
        .into_iter()
        .flat_map(|names| &names.subagents)
        .filter_map(|named| Some((named, named.called.as_deref()?)));
    let Said { title, others } = said(to, called.clone().count());
    let mut line = call_line(toggle.line_id(), agent::ICON, title).shows_output(true);
    for (index, (subagent, name)) in called.enumerate() {
        let mut chip = look::chip(look::ChipKind::Subagent, look::ChipSize::Regular, name.to_string());
        if names.is_some_and(|names| names.apart) {
            let id = toggle.key.element(&format!("open-subagent/{index}"));
            let show = agent::show_tab(Opens::Subagent(subagent.id.clone()), name, &toggle.shared.this);
            chip = chip.on_click(id, show);
        }
        line = line.chip(chip);
    }
    if let Some(subagent) = names.and_then(Names::opened).filter(|named| named.called.is_none()) {
        let id = toggle.key.element("open-subagent");
        line = line.action(agent::open_tab(id, Opens::Subagent(subagent.id.clone()), UNTITLED, &toggle.shared.this));
    }
    line.when_some(others, CallLine::note)
}

#[cfg(test)]
mod tests {
    use client_core::calls::ToSubagents;
    use protocol::model::SubagentId;

    use super::{Said, said};

    #[test]
    fn a_call_counts_the_subagents_it_cannot_name() {
        let ids: Vec<SubagentId> = ["thread-1", "thread-2", "conv-7"].map(Into::into).to_vec();
        let wait = ToSubagents::Wait { subagents: &ids };
        let stop = ToSubagents::Stop { subagent: &ids[0] };

        let others = Some("and 2 others".to_string());
        assert_eq!(said(&wait, 1), Said { title: "Wait for", others });
        assert_eq!(said(&stop, 1).others, None, "naming all it names");
        assert_eq!(said(&stop, 0), Said { title: "Stop a subagent", others: None });
    }
}
