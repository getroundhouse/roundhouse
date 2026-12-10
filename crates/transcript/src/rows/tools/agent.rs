//! The subagent's work is kept apart, in the subagent tab, so it's drawn from the subagent's record. For an agent that
//! doesn't record its subagents' work, as Antigravity's doesn't, opened, it shows what it was asked, then what its call
//! sent back, under a rule.

use client_core::calls::agent::{self, Agent};
use client_core::calls::count;
use client_core::tasks::Says;
use client_core::tool_servers::ToolServerNames;
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _,
    WeakEntity, Window, div,
};
use look::{Lined as _, Typeset as _};
use protocol::event::{AgentTask, TaskKind};
use protocol::model::{SubagentId, SubagentStatus, ToolUseId};

use super::line::{Line, Part};
use super::{Answer, Subagent, Toggle, block, line};
use crate::find::{FindLook, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::model_names::model_name;
use crate::rows::shown::Gather;
use crate::rows::{render_block, written};
use crate::selection::Selection;
use crate::transcript::Transcript;

pub(in crate::rows) const ICON: IconName = IconName::Bot;

pub(super) fn draw(
    call: &Agent,
    answer: Option<&Answer>,
    subagent: Option<&Subagent>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let mut line =
        Line::new(ICON, call.title())
            .copies(call.prompt.unwrap_or_else(|| call.title()).to_string())
            .part(agent::shown_kind(call.kind).map(|kind| {
                Part::Chip(look::chip(look::ChipKind::Subagent, look::ChipSize::Regular, kind.to_string()))
            }))
            .part(standing(subagent).map(|standing| Part::Note(standing.into())));
    // The tab reads the work of the subagent its call started, which only a hub that keeps it apart can, whether or not
    // its record has come, or ever will, as for one recorded before the agent said when its subagents started.
    if let Some(subagent) = subagent.filter(|s| s.apart) {
        let id = ElementId::Name(format!("open-subagent/{}", subagent.call).into());
        line = line.action(open_tab(id, Opens::StartedBy(subagent.call.clone()), call.title(), &toggle.shared.this));
    }
    if call.described().is_some() {
        line = line.found(toggle);
    }
    let opened = || {
        Some(match subagent {
            Some(subagent) if subagent.apart => page(call, answer, subagent, toggle, window, cx),
            Some(_) | None => unrecorded(call, answer, toggle, window, cx),
        })
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}

/// While its work is kept apart, what it's done lately, which changes as it works, isn't found.
pub(super) fn shown(
    call: &Agent,
    answer: Option<&Answer>,
    subagent: Option<&Subagent>,
    key: &ItemKey,
    gather: &mut Gather,
) {
    if let Some(title) = call.described() {
        gather.plain(key, Text::Title, title);
    }
    line::shown_failure(answer, false, key, gather);
    gather.inside(key, Fold::Output, |gather| {
        if let Some(prompt) = call.prompt {
            gather.written(key, Text::Asked, prompt);
        }
        let report = match subagent {
            Some(subagent) if subagent.apart => apart_report(answer, subagent),
            Some(_) | None => answered(answer),
        };
        if let Some(report) = report {
            gather.written(key, Text::Report, report);
        }
    });
}

fn standing(subagent: Option<&Subagent>) -> Option<String> {
    let subagent = subagent?;
    let calls = (subagent.calls > 0).then(|| count(subagent.calls, "call", "calls"));
    let record = subagent.record.as_deref();
    let ended = record.and_then(|record| match record.status {
        SubagentStatus::Failed => Some("Failed"),
        SubagentStatus::Stopped => Some("Stopped"),
        SubagentStatus::Working | SubagentStatus::Finished | SubagentStatus::Unknown => None,
    });
    let model = record.and_then(|record| record.model.as_ref()).map(model_name);
    let words: Vec<String> = ended.map(str::to_string).into_iter().chain(model).chain(calls).collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Opens {
    Subagent(SubagentId),
    /// Found as the button's clicked, since its row may not be drawn again when the record comes.
    StartedBy(ToolUseId),
}

impl Opens {
    /// The subagent `task` opens, as its agent names it, or else as the one its call started, once the agent has said
    /// either.
    pub(in crate::rows) fn task(task: &AgentTask) -> Option<Opens> {
        if task.kind != TaskKind::Subagent {
            return None;
        }
        task.subagent.clone().map(Opens::Subagent).or_else(|| task.call.clone().map(Opens::StartedBy))
    }
}

/// The title of a task's tab, which is untitled until its record comes.
pub(in crate::rows) fn tab_title(task: &AgentTask, servers: &ToolServerNames) -> String {
    Says::of(task, servers).map_or_else(|| agent::UNTITLED.to_string(), Says::into_words)
}

/// Outlined, as a button that opens something is, so it reads as the way in, apart from the call's line, whose click
/// opens the call where it is.
pub(in crate::rows) fn open_tab(id: ElementId, opens: Opens, title: &str, this: &WeakEntity<Transcript>) -> AnyElement {
    let (this, title) = (this.clone(), title.to_string());
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Small, "Open")
        .icon(IconName::ArrowUpRight)
        .tooltip("Open in the subagent tab")
        .on_click(move |_, _, cx| {
            // The line under it would take the click too, and open or close the call.
            cx.stop_propagation();
            let _ = this.update(cx, |transcript, cx| transcript.open_subagent(&opens, title.clone(), cx));
        })
        .into_any_element()
}

/// Quieter than what it reported, which is the outcome, under the word Asked, since a prompt is what a person sends.
/// The call and the subagent tab both start with it.
pub(in crate::rows) fn prompt_block(
    key: &ItemKey,
    text: impl FnOnce(ElementId) -> AnyElement,
    drags: &Selection,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let id = Text::Asked.element(key);
    let text = div()
        .id(id.clone())
        .typeset(look::Type::Body, window)
        .text_color(colors.text_muted)
        .child(text(block::scroll_id(&id)));
    v_flex()
        .mt(look::Space::XSmall)
        .gap(look::Space::XSmall)
        .pl(look::Space::Medium)
        .border_l(look::QUOTE_RULE)
        .border_color(colors.edge)
        .child(div().typeset(look::Type::Detail, window).text_color(colors.text_faint).child("Asked"))
        .child(block::scrolling(drags, &id, text.test_support()))
        .into_any_element()
}

/// First of what the call draws.
fn asked(call: &Agent, toggle: &Toggle, window: &Window, cx: &App) -> Option<AnyElement> {
    let prompt = call.prompt?;
    let text = |area| written(toggle, Text::Asked, prompt, Some(area), crate::texts::Draws::default());
    Some(prompt_block(toggle.key, text, &toggle.shared.selection, window, cx))
}

/// Draws a subagent's report under a rule and a heading, so it carries more weight than what it was asked.
pub(in crate::rows) fn report_block(key: &ItemKey, text: impl IntoElement, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let heading = div().typeset(look::Type::Body, window).emphasis().text_color(colors.text).child("Report");
    v_flex()
        .mt(look::Space::XSmall)
        .gap(look::Space::Small)
        .pt(look::Space::Medium)
        .line_over(cx)
        .child(heading)
        .child(div().id(key.element("report")).child(text).test_support())
}

/// A subagent run in the foreground reports in its call's result too, which is all there is until its record comes.
fn apart_report<'a>(answer: Option<&'a Answer>, subagent: &'a Subagent) -> Option<&'a str> {
    match &subagent.record {
        Some(record) if record.status == SubagentStatus::Working => None,
        Some(record) => record.report.as_deref(),
        None => answered(answer),
    }
}

fn answered(answer: Option<&Answer>) -> Option<&str> {
    answer.and_then(Answer::success).filter(|text| says_something(text))
}

/// Whether `text` holds more than space. A subagent started in the background sends back nothing.
fn says_something(text: &str) -> bool {
    !text.trim().is_empty()
}

fn page(
    call: &Agent,
    answer: Option<&Answer>,
    subagent: &Subagent,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    // Made in the order they're shown, which is the order a call nested in another's row has its texts placed in.
    let asked = asked(call, toggle, window, cx);
    // It changes as the subagent works, so nothing's found in it.
    let unfound = FindLook::default();
    let drawn: Vec<AnyElement> = (subagent.lately.iter())
        .filter_map(|(block, drawing)| {
            let nested = Toggle::of(drawing, toggle.seq, toggle.in_row.nesting(), toggle.shared, &unfound);
            render_block(&nested, block, drawing, window, cx)
        })
        .collect();
    let lately = (!drawn.is_empty()).then(|| {
        v_flex()
            .gap(look::Space::XSmall)
            .child(
                div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_faint).child("Working on"),
            )
            .children(drawn)
    });
    v_flex()
        .mt(look::Space::XSmall)
        .mb(look::Space::Small)
        .gap(look::Space::Small)
        .children(asked)
        .children(lately)
        // A report names no images the hub kept, so only one written into it is drawn, and it loads in the call's row.
        .when_some(apart_report(answer, subagent), |d, report| {
            d.child(report_block(toggle.key, report_text(report, toggle), window, cx))
        })
        .into_any_element()
}

/// Last of what the call draws.
fn report_text(report: &str, toggle: &Toggle) -> AnyElement {
    let draws = crate::texts::Draws::default()
        .images(&toggle.shared.linked, toggle.seq, &[])
        .chips(&toggle.shared.references, crate::texts::Of::Event(toggle.seq));
    written(toggle, Text::Report, report, None, draws)
}

fn unrecorded(call: &Agent, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    // Made in the order they're shown, which is the order a call nested in another's row has its texts placed in.
    let asked = asked(call, toggle, window, cx);
    // The rule is on the column's left edge, like everything else, and what's drawn sits in from it to show it's
    // nested.
    v_flex()
        .pl(look::Space::Medium)
        .mt(look::Space::XSmall)
        .mb(look::Space::Small)
        .gap(look::Space::Small)
        .line_left(cx)
        .children(asked)
        // A call's result names no images, so only one written into the report is drawn.
        .when_some(answered(answer), |d, report| d.child(report_text(report, toggle)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::event::{AgentTask, TaskKind};
    use protocol::model::{ModelName, Subagent as Record, SubagentStatus};

    use super::{Opens, Subagent, standing};
    use crate::fixtures::record;

    fn kept(record: Record) -> Subagent {
        let calls = usize::try_from(record.calls).unwrap();
        Subagent { call: record.call.clone(), calls, apart: true, record: Some(Arc::new(record)), lately: Vec::new() }
    }

    #[test]
    fn a_subagent_s_line_says_how_it_ended_unless_it_finished_then_its_model_then_its_calls() {
        let haiku = Some(ModelName::named("claude-haiku-5-5"));
        let at = |status, model: &Option<ModelName>, calls| {
            standing(Some(&kept(Record { model: model.clone(), calls, ..record("agent", status) })))
        };

        assert_eq!(at(SubagentStatus::Working, &haiku, 3).as_deref(), Some("Haiku 5.5 · 3 calls"));
        assert_eq!(at(SubagentStatus::Finished, &haiku, 1).as_deref(), Some("Haiku 5.5 · 1 call"));
        assert_eq!(at(SubagentStatus::Failed, &haiku, 3).as_deref(), Some("Failed · Haiku 5.5 · 3 calls"));
        assert_eq!(at(SubagentStatus::Working, &haiku, 0).as_deref(), Some("Haiku 5.5"), "before its first call");
        assert_eq!(at(SubagentStatus::Working, &None, 3).as_deref(), Some("3 calls"), "before it's replied");
        assert_eq!(at(SubagentStatus::Working, &None, 0), None);
        assert_eq!(standing(None), None, "no record");
    }

    /// It outlives the call that started it, as when the agent carries on with it by another call.
    #[test]
    fn a_subagent_s_task_opens_the_subagent_it_names_or_else_the_one_its_call_started() {
        let task = |kind, call: Option<&str>, subagent: Option<&str>| AgentTask {
            call: call.map(Into::into),
            subagent: subagent.map(Into::into),
            ..AgentTask::new("t", kind)
        };

        let carried_on = task(TaskKind::Subagent, Some("send"), Some("a1"));
        assert_eq!(Opens::task(&carried_on), Some(Opens::Subagent("a1".into())));
        let by_call = task(TaskKind::Subagent, Some("agent"), None);
        assert_eq!(Opens::task(&by_call), Some(Opens::StartedBy("agent".into())));
        assert_eq!(Opens::task(&task(TaskKind::Subagent, None, None)), None, "until its agent says");
        assert_eq!(Opens::task(&task(TaskKind::Command, Some("bash"), Some("a1"))), None);
    }
}
