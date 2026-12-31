//! Calls in a row to the same tool, which the chat shows as one line until it's opened. The hub works them out, since
//! an app can hold only some of the calls, and one that fails late splits its group.

use std::ops::{ControlFlow, RangeInclusive};

use protocol::capability::calls::{Call, CallKind};
use protocol::capability::setup::ServerName;
use protocol::client::reader::{Item, Order};
use protocol::client::window::CallGroup;
use protocol::event::ContentBlock;
use protocol::worker;

use super::{in_the_background, shown_by_another_item, typed};
use crate::{chunked, has_no_line, visible_call};

pub const MIN_CALLS: u32 = 3;

/// How an item stands to the calls around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InGroup<T> {
    Joins(T),
    /// It has no line, so the calls on either side of it are still in a row.
    Passes,
    Ends,
}

/// By identifiers, since different tools can have the same displayed name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub kind: CallKind,
    pub server: Option<ServerName>,
    pub name: Option<String>,
}

pub fn in_group(item: &Item) -> InGroup<Tool> {
    if has_no_line(item) {
        return InGroup::Passes;
    }
    // A prompt still waiting comes after every call.
    let Some(content) = item.block() else { return InGroup::Ends };
    match content {
        ContentBlock::Call { call, .. }
            if visible_call(content).is_none() || shown_by_another_item(call, item.reply.as_deref()) =>
        {
            InGroup::Passes
        }
        ContentBlock::Call { call, .. } if proposes(call) => InGroup::Ends,
        ContentBlock::Call { .. } => tool(item).map_or(InGroup::Ends, InGroup::Joins),
        ContentBlock::CallResult { .. } if item.paired.is_some() => InGroup::Passes,
        ContentBlock::Thinking { text, .. } if text.is_empty() => InGroup::Passes,
        ContentBlock::Unknown => InGroup::Passes,
        ContentBlock::Text { .. }
        | ContentBlock::Thinking { .. }
        | ContentBlock::Image { .. }
        | ContentBlock::CallResult { .. } => InGroup::Ends,
    }
}

/// The chat draws the proposal in its place.
fn proposes(call: &Call) -> bool {
    let Call::Mcp { server, tool, .. } = call else { return false };
    server.as_str() == worker::TOOLS_SERVER && worker::is_proposal_tool(tool)
}

/// `None` for a call that keeps a separate line, such as one that failed or says what it's for.
pub fn tool(item: &Item) -> Option<Tool> {
    let Some(ContentBlock::Call { call, .. }) = item.block() else { return None };
    if matches!(call, Call::Unknown)
        || item.reply.as_ref().map_or(item.dropped.is_some(), |r| r.is_error || r.denied.is_some())
    {
        return None;
    }
    let background = item.background.is_some() || item.reply.as_ref().is_some_and(|r| in_the_background(&r.output));
    let kind = typed::group_kind(call, background, chunked(item))?;
    let mut tool = Tool { kind, server: None, name: None };
    if let Call::Mcp { server, tool: name, .. } = call {
        tool.server = Some(server.clone());
        tool.name = Some(name.clone());
    } else if let Call::Other { tool: name, .. } = call {
        tool.name = Some(name.clone());
    }
    Some(tool)
}

/// Finds the groups with a call in `window`, given the items in the chat's order. Start before the window and go on
/// past it for a group that crosses either edge.
pub struct Groups<T> {
    window: RangeInclusive<Order>,
    found: Vec<CallGroup>,
    current: Option<Current<T>>,
}

struct Current<T> {
    tool: T,
    first: Order,
    head: Option<Order>,
    last: Order,
    calls: u32,
}

impl<T: PartialEq> Groups<T> {
    pub fn within(window: RangeInclusive<Order>) -> Self {
        Self { window, found: Vec::new(), current: None }
    }

    /// Breaks once no later item can be in a group that reaches the window.
    pub fn push(&mut self, at: Order, item: InGroup<T>) -> ControlFlow<()> {
        let past = at > *self.window.end();
        match item {
            InGroup::Passes => {}
            InGroup::Ends => self.end(),
            InGroup::Joins(tool) => {
                if self.current.as_ref().is_some_and(|group| group.tool != tool) {
                    self.end();
                }
                if past && self.current.is_none() {
                    return ControlFlow::Break(());
                }
                let group = self.current.get_or_insert(Current { tool, first: at, head: None, last: at, calls: 0 });
                group.last = at;
                group.calls += 1;
                if group.head.is_none() && self.window.contains(&at) {
                    group.head = Some(at);
                }
            }
        }
        if past && self.current.is_none() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    }

    pub fn finish(mut self) -> Vec<CallGroup> {
        self.end();
        self.found
    }

    fn end(&mut self) {
        if let Some(Current { first, head: Some(head), last, calls, .. }) = self.current.take()
            && calls >= MIN_CALLS
        {
            self.found.push(CallGroup { first: first.id, head, last, calls });
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::reader::ItemId;
    use protocol::model::{Place, Seq};

    use super::InGroup::{Ends, Joins, Passes};
    use super::*;

    fn at(place: u64) -> Order {
        Order { position: Place::new(place), id: ItemId { seq: Seq::new(place), member: 0 } }
    }

    /// The groups, and how many items it read to find them.
    fn found(window: RangeInclusive<u64>, items: &[InGroup<char>]) -> (Vec<(u64, u64, u64, u32)>, usize) {
        let mut groups = Groups::within(at(*window.start())..=at(*window.end()));
        let mut read = 0;
        for (place, item) in (1..).zip(items) {
            read += 1;
            if groups.push(at(place), item.clone()).is_break() {
                break;
            }
        }
        let found = groups.finish();
        let places = |group: &CallGroup| {
            (group.first.seq.get(), group.head.position.get(), group.last.position.get(), group.calls)
        };
        (found.iter().map(places).collect(), read)
    }

    #[test]
    fn a_group_is_whole_where_the_window_cuts_it() {
        let items = [Ends, Joins('a'), Joins('a'), Passes, Joins('a'), Joins('a'), Ends, Joins('a')];
        let whole = (2, 2, 6, 4);

        assert_eq!(found(1..=8, &items).0, [whole]);
        assert_eq!(found(1..=2, &items), (vec![whole], 7), "it stops at the end of the last group the window cuts");
        assert_eq!(found(4..=5, &items).0, [(2, 5, 6, 4)], "its line goes on the first call in the window");
        assert!(found(4..=4, &items).0.is_empty(), "none of its calls are in the window");
    }

    #[test]
    fn two_calls_or_calls_to_different_tools_are_not_a_group() {
        let items = [Joins('a'), Joins('a'), Joins('b'), Joins('b'), Joins('b'), Joins('a'), Ends];

        assert_eq!(found(1..=7, &items).0, [(3, 3, 5, 3)]);
        assert_eq!(found(1..=2, &items), (vec![], 3), "a group that starts after the window isn't in it");
    }
}
