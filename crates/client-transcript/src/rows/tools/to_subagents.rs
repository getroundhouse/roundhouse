//! Opened, a message shows what it said, as what the subagent was asked, then what came back.

use ::transcript::calls::agent::UNTITLED;
use ::transcript::calls::{count, first_line, subagents, typed};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window};
use protocol::capability::calls::Call;

use super::agent::{self, Opens};
use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line};
use crate::find::Part as Text;
use crate::rows::around::Names;
use crate::rows::written;

pub(super) fn draw(
    to: &Call,
    answer: Option<&Answer>,
    names: Option<&Names>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let mut line = heading(to, names, toggle);
    let message = if let Call::MessageSubagent(to) = to { Some(to.message.as_str()) } else { None };
    if let Some(message) = message {
        line = line.summary(first_line(message).to_string());
    }
    let output = answer.and_then(Answer::details);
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
    title: String,
    /// Such as `and 1 other`.
    others: Option<String>,
}

/// Where no record says, only what it does, such as `Wait for subagents`.
fn said(to: &Call, called: usize) -> Said {
    if called == 0 {
        return Said { title: typed::title(to), others: None };
    }
    let unnamed = subagents::targets(to).unwrap_or_default().len().saturating_sub(called);
    let others = (unnamed > 0).then(|| format!("and {}", count(unnamed, "other", "others")));
    let verb = if matches!(to, Call::MessageSubagent(_)) {
        "Message"
    } else if matches!(to, Call::WaitForSubagents(_)) {
        "Wait for"
    } else {
        "Stop"
    };
    Said { title: verb.to_string(), others }
}

fn heading(to: &Call, names: Option<&Names>, toggle: &Toggle) -> CallLine {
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
    use protocol::capability::calls::Call;
    use protocol::capability::calls::call::{StopSubagent, WaitForSubagents};
    use protocol::model::SubagentId;

    use super::{Said, said};

    #[test]
    fn a_call_counts_the_subagents_it_cannot_name() {
        let ids: Vec<SubagentId> = ["thread-1", "thread-2", "conv-7"].map(Into::into).to_vec();
        let wait = Call::WaitForSubagents(WaitForSubagents { subagents: ids.clone(), timeout_ms: None });
        let stop = Call::StopSubagent(StopSubagent { subagent: ids[0].clone() });

        let others = Some("and 2 others".to_string());
        assert_eq!(said(&wait, 1), Said { title: "Wait for".into(), others });
        assert_eq!(said(&stop, 1).others, None, "naming all it names");
        assert_eq!(said(&stop, 0), Said { title: "Stop a subagent".into(), others: None });
    }
}
