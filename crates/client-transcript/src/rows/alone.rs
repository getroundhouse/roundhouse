//! The subagent tab, which starts with what it was asked and ends with its report.

use std::sync::Arc;
use std::time::Duration;

use ::transcript::calls::count;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Window};
use protocol::model::{Seq, Subagent, SubagentStatus};

use super::tools::agent;
use super::{Shared, from_blocks, row, turn_times};
use crate::find::{self, Part};
use crate::item_key::ItemKey;
use crate::model_names::model_name;
use crate::texts::{Draws, Of, TextAt, Written};
use crate::transcript::Model;

/// Such as `Finished · Haiku 5.5 · 3 calls · 18k context · 12s`. Its tokens are called its context, since they're what
/// its conversation holds, where its calls are a total.
pub fn subagent_standing(subagent: &Subagent) -> String {
    // One this build doesn't know isn't given a word, as the call's line gives it none.
    let status = match subagent.status {
        SubagentStatus::Working => Some("Working"),
        SubagentStatus::Finished => Some("Finished"),
        SubagentStatus::Failed => Some("Failed"),
        SubagentStatus::Stopped => Some("Stopped"),
        SubagentStatus::Unknown => None,
    };
    let calls = count(usize::try_from(subagent.calls).unwrap_or(usize::MAX), "call", "calls");
    let took = subagent.ended_at_ms.map(|ended| {
        turn_times::took(Duration::from_millis(u64::try_from(ended - subagent.started_at_ms).unwrap_or(0)))
    });
    let model = subagent.model.as_ref().map(model_name);
    let context = subagent.context_tokens.map(|tokens| format!("{} context", written_counts::shortened(tokens)));
    [status.map(str::to_string), model, Some(calls), context, took]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn shown(m: &Model) -> Option<&Subagent> {
    m.subagents.get(m.alone.as_ref()?).map(Arc::as_ref)
}

pub(super) fn head(m: &Model, shared: &Shared, window: &Window, cx: &App) -> Option<AnyElement> {
    let subagent = shown(m)?;
    let prompt = subagent.prompt.as_deref()?;
    let key = ItemKey::Call(subagent.call.clone());
    let element = find::view_id(&(key.clone(), Part::Asked));
    let text = |area| {
        from_blocks(
            &Written::unfound(TextAt::first_of(Of::Head), element, prompt).in_area(area),
            Draws::default(),
            shared,
        )
    };
    let asked = agent::prompt_block(&key, text, &shared.selection, window, cx);
    Some(row().child(asked).into_any_element())
}

pub(super) fn foot(m: &Model, shared: &Shared, window: &Window, cx: &App) -> Option<AnyElement> {
    let report = report(m)?;
    let key = ItemKey::Call(shown(m)?.call.clone());
    let element = find::view_id(&(key.clone(), Part::Report));
    let draws = shared.agent_text(Of::Foot);
    let report = from_blocks(&Written::unfound(TextAt::first_of(Of::Foot), element, report), draws, shared);
    Some(row().child(agent::report_block(&key, report, window, cx)).into_any_element())
}

fn report(m: &Model) -> Option<&str> {
    shown(m).filter(|subagent| subagent.status != SubagentStatus::Working)?.report.as_deref()
}

/// The events whose words the tab's report says again.
pub(crate) fn said_in_report(m: &Model) -> &[Seq] {
    shown(m).map_or(&[], |subagent| &subagent.report_repeats)
}

#[cfg(test)]
mod tests {
    use protocol::model::{ModelName, Subagent, SubagentStatus};

    use super::subagent_standing;
    use crate::fixtures::record;

    fn subagent(status: SubagentStatus, report: Option<&str>) -> Subagent {
        Subagent {
            kind: Some("Explore".into()),
            description: Some("Find checks".into()),
            prompt: Some("Look".into()),
            started_at_ms: 1_000,
            ended_at_ms: (status != SubagentStatus::Working).then_some(13_000),
            calls: 3,
            report: report.map(str::to_string),
            ..record("agent", status)
        }
    }

    #[test]
    fn where_a_subagent_stands_says_how_it_ended_its_model_its_calls_its_context_and_how_long_it_took() {
        let finished = subagent(SubagentStatus::Finished, Some("Done."));
        let working = Subagent { calls: 1, ..subagent(SubagentStatus::Working, None) };
        let on_haiku = Subagent { model: Some(ModelName::named("claude-haiku-5-5")), ..finished.clone() };
        let counted = Subagent { context_tokens: Some(18_240), ..on_haiku.clone() };
        let counting = Subagent { context_tokens: Some(950), ..working.clone() };

        assert_eq!(subagent_standing(&counted), "Finished · Haiku 5.5 · 3 calls · 18k context · 12s");
        assert_eq!(subagent_standing(&counting), "Working · 1 call · 950 context");
        assert_eq!(subagent_standing(&on_haiku), "Finished · Haiku 5.5 · 3 calls · 12s", "before the agent counts");
        assert_eq!(subagent_standing(&finished), "Finished · 3 calls · 12s", "before it's replied");
        assert_eq!(subagent_standing(&working), "Working · 1 call", "how long it took is for once it's done");
        assert_eq!(subagent_standing(&subagent(SubagentStatus::Stopped, None)), "Stopped · 3 calls · 12s");
        assert_eq!(subagent_standing(&subagent(SubagentStatus::Unknown, None)), "3 calls · 12s", "one it doesn't know");
    }
}
