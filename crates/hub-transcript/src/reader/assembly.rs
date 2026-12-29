use protocol::client::reader::{Field, Item, ItemId, Order, Partial};
use protocol::event::{EventBody, EventTiming};
use protocol::model::{AgentKind, InteractionMode, Place, RunId, Seq, Settlement, SubagentId, TaskId};

use super::{body, links};
use crate::{Role, placement};

pub struct Input<'a> {
    pub event: &'a EventBody,
    pub order: Order,
    pub run: Option<RunId>,
    pub recorded_at_ms: i64,
    pub timing: Option<EventTiming>,
    pub interaction: InteractionMode,
    pub agent: Option<AgentKind>,
    pub place: Place,
    pub settled: Option<(Seq, Settlement)>,
    pub preview: Option<Preview>,
    pub paired: Option<ItemId>,
}

pub struct Link<'a> {
    pub role: Role,
    pub source: ItemId,
    pub event: &'a EventBody,
    pub task: Option<&'a TaskId>,
    pub child: Option<&'a SubagentId>,
    pub preview: Option<Preview>,
    pub settled: Option<(Seq, Settlement)>,
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub bytes: usize,
    pub preview: String,
}

#[expect(clippy::wildcard_enum_match_arm, reason = "Only block lists split into several items")]
pub fn member_count(event: &EventBody) -> usize {
    match event {
        EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => blocks.len().max(1),
        _ => 1,
    }
}

/// Skip events whose contributions arrive through links, prompt delivery or diagnostics.
pub fn context_only(body: &EventBody) -> bool {
    use EventBody as E;
    matches!(
        body,
        E::PromptTaken { .. }
            | E::PromptDropped { .. }
            | E::PromptUnconfirmed { .. }
            | E::AgentInit { .. }
            | E::AgentState { .. }
            | E::AgentTasks { .. }
            | E::AgentLimits { .. }
            | E::AgentOther { .. }
            | E::SubagentStarted { .. }
            | E::SubagentContext { .. }
            | E::SubagentEnded { .. }
            | E::TaskChanged { .. }
            | E::ToolCallDropped { .. }
            | E::GoalResolved { .. }
            | E::QuestionWithdrawn { .. }
            | E::CommandStarted { .. }
            | E::CommandEnded { .. }
            | E::AgentCompacting { .. }
            | E::ChatTitleChecked(_)
            | E::WorkspaceTitleChecked(_)
            | E::Diagnostic { .. }
    )
}

/// Keep short messages intact. Longer fields can be read independently without growing a whole window.
pub fn item(input: Input<'_>, links: &[Link<'_>]) -> Option<Item> {
    let mut item = full_item(input, links)?;
    for field in [Field::Body, Field::Command, Field::Content, Field::Output, Field::Report] {
        if item.partials.iter().any(|p| p.field == field) {
            continue;
        }
        let Some(text) = item.text(field) else { continue };
        if text.len() > 16 * 1024 {
            let bytes = text.len();
            let preview = text[..text.floor_char_boundary(1024)].to_owned();
            shorten(&mut item, field, bytes, preview)?;
        }
    }
    Some(item)
}

fn shorten(item: &mut Item, field: Field, bytes: usize, preview: String) -> Option<()> {
    let version = item.version(field)?;
    if bytes <= preview.len() || !item.restore(field, preview) {
        return None;
    }
    item.partials.push(Partial { field, version, bytes: u64::try_from(bytes).ok()? });
    Some(())
}

/// Keeps the full displayed text except for separately stored command output.
/// Links are in source order and have already been resolved by the store.
pub fn full_item(input: Input<'_>, links: &[Link<'_>]) -> Option<Item> {
    let member = usize::try_from(input.order.id.member).ok()?;
    if member >= member_count(input.event) {
        return None;
    }
    let body = body::body(input.event, member);
    let mut item = Item::new(input.order, input.place, input.recorded_at_ms, body);
    item.agent = input.agent;
    item.run = input.run;
    item.timing = input.timing;
    item.interaction = input.interaction;
    if matches!(input.event, EventBody::UserPrompt { .. }) {
        item.delivery = placement::delivery(input.settled);
        item.unconfirmed = placement::unconfirmed(input.settled);
    }
    item.paired = input.paired;
    links::apply(&mut item, links);
    let preview = input.preview.or_else(|| {
        let reply = item.reply.as_ref()?;
        links.iter().find(|link| link.role == Role::Result && link.source == reply.source)?.preview.clone()
    });
    if let Some(preview) = preview {
        shorten(&mut item, Field::Output, preview.bytes, preview.preview)?;
    }
    Some(item)
}
