//! Only the local view sees the title and summary. Copying uses the same projection
//! as every other event.
use std::time::Duration;

use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _};
use look::Space;
use protocol::event::titles::{ChatTitleCheck, Check, Outcome, Reason, Transition, WorkspaceTitleCheck};

use super::row::{field, fields};
use crate::model_names::turn_model_name;

#[derive(Clone, Copy)]
pub(super) enum TitleCheck<'a> {
    Chat(&'a ChatTitleCheck),
    Workspace(&'a WorkspaceTitleCheck),
}

impl<'a> TitleCheck<'a> {
    pub(super) fn result(self) -> &'a Check {
        match self {
            Self::Chat(chat) => &chat.check,
            Self::Workspace(workspace) => &workspace.check,
        }
    }

    pub(super) fn heading(self) -> (String, String) {
        let check = self.result();
        let what = match self {
            Self::Chat(_) => "Chat title",
            Self::Workspace(_) => "Workspace title",
        };
        let outcome = match check.outcome {
            Outcome::Supplied => return ("Initial title".into(), "Supplied by starting chat".into()),
            Outcome::Changed => "changed",
            Outcome::Kept => "kept",
            Outcome::Skipped => "check skipped",
            Outcome::Failed => "check failed",
            Outcome::Superseded => "result ignored",
            Outcome::Unknown => "checked",
        };
        let note = if let Some(why) = check.reason {
            reason(why).to_owned()
        } else {
            let topic = match self {
                Self::Chat(chat) if chat.turn_seq.is_none() => Some("First prompt".to_owned()),
                Self::Chat(chat) => chat.transition.map(|t| transition(t).to_owned()),
                Self::Workspace(workspace) => workspace.chats.map(|n| match n {
                    1 => "1 chat".to_owned(),
                    _ => format!("{n} chats"),
                }),
            };
            let took = duration(check.duration_ms);
            match topic {
                Some(topic) => format!("{topic} · {took}"),
                None => took,
            }
        };
        (format!("{what} {outcome}"), note)
    }

    pub(super) fn details(self, agent: Option<&str>, cx: &App) -> Div {
        match self {
            Self::Chat(chat) => chat_details(chat, agent, cx),
            Self::Workspace(workspace) => {
                let mut counts = Vec::new();
                if let Some(n) = workspace.chats {
                    counts.push(field("Chats", n.to_string(), cx));
                }
                counts.push(field("Changed titles", workspace.changed_titles.to_string(), cx));
                if let Some(n) = workspace.summaries {
                    counts.push(field("Summaries", n.to_string(), cx));
                }
                if workspace.check.reason.is_some() {
                    counts.push(field("Duration", duration(workspace.check.duration_ms), cx));
                }
                model(&workspace.check, agent, cx).child(fields(counts))
            }
        }
    }
}

fn model(check: &Check, agent: Option<&str>, cx: &App) -> Div {
    let group = v_flex().gap(Space::XSmall);
    let Some(selection) = &check.selection else { return group };
    let mut items = vec![
        field("Agent", agent.unwrap_or(selection.agent.as_str()).to_owned(), cx),
        field("Model", turn_model_name(&selection.model), cx),
    ];
    if let Some(effort) = selection.effort.label() {
        items.push(field("Effort", effort.to_owned(), cx));
    }
    group.child(fields(items))
}

fn chat_details(chat: &ChatTitleCheck, agent: Option<&str>, cx: &App) -> Div {
    let mut facts = Vec::new();
    let effect = match chat.check.outcome {
        Outcome::Supplied => return accepted(chat, v_flex().gap(Space::XSmall), cx),
        Outcome::Kept | Outcome::Changed => None,
        Outcome::Failed | Outcome::Skipped => Some("Unchanged"),
        Outcome::Superseded => Some("Not updated by this check"),
        Outcome::Unknown => Some("Unknown"),
    };
    if let Some(effect) = effect {
        facts.push(field("Duration", duration(chat.check.duration_ms), cx));
        facts.push(field("Chat title", effect, cx));
    }
    if chat.turn_seq.is_none() {
        facts.push(field("Context", "First prompt", cx));
        if chat.issue_headline_included {
            facts.push(field("GitHub issue", "Headline included", cx));
        }
    } else if effect.is_none() {
        let turns = match chat.input_turn_seqs.len() {
            1 => "1 turn".to_owned(),
            n => format!("{n} turns"),
        };
        facts.push(field("Context", turns, cx));
    }
    if let Some(seq) = chat.prior_summary_seq {
        facts.push(field("Prior summary", format!("Event {seq}"), cx));
    }
    if let Some(change) = chat.transition {
        facts.push(field("Transition", transition(change), cx));
    }
    let mut view = model(&chat.check, agent, cx).child(fields(facts));
    if effect.is_some() {
        if chat.workspace_named
            && let Some(title) = &chat.proposed_title
        {
            view = view.child(field("Workspace title", title.to_string(), cx));
        }
        return view;
    }
    accepted(chat, view, cx)
}

fn accepted(chat: &ChatTitleCheck, mut view: Div, cx: &App) -> Div {
    if !chat.input_turn_seqs.is_empty() {
        let turns = chat.input_turn_seqs.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let label = if chat.input_turn_seqs.len() == 1 { "Turn event" } else { "Turn events" };
        view = view.child(field(label, turns, cx));
    }
    let changed = chat.check.outcome == Outcome::Changed;
    if let Some(previous) = &chat.previous_title {
        let label = if changed { "Previous title" } else { "Title" };
        view = view.child(field(label, previous.to_string(), cx));
    }
    if (changed || chat.check.outcome == Outcome::Supplied)
        && let Some(title) = &chat.proposed_title
    {
        let label = if changed { "New title" } else { "Chat title" };
        view = view.child(field(label, title.to_string(), cx));
    }
    if chat.workspace_named {
        view = view.child(field("Workspace title", "Set to the same title", cx));
    }
    let Some(context) = &chat.context else { return view };
    if let Some(text) = &context.responsibility {
        view = view.child(field("Responsibility", text.clone(), cx));
    }
    if context.goal != context.responsibility
        && let Some(text) = &context.goal
    {
        view = view.child(field("Goal", text.clone(), cx));
    }
    if let Some(text) = &context.focus {
        view = view.child(field("Focus", text.clone(), cx));
    }
    view.children(context.earlier_goals.iter().map(|text| field("Earlier goal", text.clone(), cx)))
}

fn transition(change: Transition) -> &'static str {
    match change {
        Transition::Same => "Same goal",
        Transition::Refine => "Refined goal",
        Transition::New => "New goal",
        Transition::Resume1 | Transition::Resume2 => "Resumed goal",
        Transition::Unknown => "Unknown",
    }
}

fn reason(reason: Reason) -> &'static str {
    match reason {
        Reason::Manual => "Named by hand",
        Reason::NoModel => "No level 1 model",
        Reason::NoExchange => "No exchange to summarize",
        Reason::InvalidReply => "Invalid reply",
        Reason::TimedOut => "Timed out",
        Reason::RequestFailed => "Request failed",
        Reason::NewPrompt => "New prompt",
        Reason::NewTurn => "New turn",
        Reason::AgentChanged => "Agent changed",
        Reason::TitleChanged => "Title changed",
        Reason::Disabled => "Automatic titles off",
        Reason::Unavailable => "Unavailable",
        Reason::InputsChanged => "Inputs changed",
        Reason::Busy => "Another check in progress",
        Reason::Unknown => "Unknown reason",
    }
}

fn duration(ms: u64) -> String {
    if ms < 1000 { format!("{ms} ms") } else { format!("{:.1} s", Duration::from_millis(ms).as_secs_f64()) }
}
