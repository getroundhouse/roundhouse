//! A move chooses the next range. Only the subscription sends its contents.
use super::reader::{Item, ItemId, Order, Writing};
use crate::model::{ClientMessageId, Place, Seq};

// Keep the common end view small. A jump may need room to scroll in both directions.
pub const INITIAL_ITEMS: u32 = 128;
pub const MAX_SIDE: u32 = 256;
pub const MAX_ITEMS: u32 = 2 * MAX_SIDE + 1;

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReaderId(pub u64);

pub struct Moves;
impl rrpc::Domain for Moves {
    type Key = ReaderId;

    const NAME: &'static str = "reader";
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    #[n(1)]
    Conversation,
    #[n(2)]
    Diagnostics,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    #[n(1)]
    Latest {
        #[n(1)]
        count: u32,
        #[n(2)]
        filter: Filter,
    },
    #[n(2)]
    Around {
        #[n(1)]
        item: ItemId,
        #[n(2)]
        before: u32,
        #[n(3)]
        after: u32,
        #[n(4)]
        filter: Filter,
    },
    /// The first item at or after this position, or the last if none follows.
    #[n(3)]
    At {
        #[n(1)]
        position: Place,
        #[n(2)]
        before: u32,
        #[n(3)]
        after: u32,
        #[n(4)]
        filter: Filter,
    },
}

impl Default for Window {
    fn default() -> Self {
        Self::LATEST
    }
}

impl Window {
    pub const LATEST: Self = Self::Latest { count: INITIAL_ITEMS, filter: Filter::Conversation };

    pub fn filter(self) -> Filter {
        match self {
            Self::Latest { filter, .. } | Self::Around { filter, .. } | Self::At { filter, .. } => filter,
        }
    }

    pub fn follows(self) -> bool {
        matches!(self, Self::Latest { .. })
    }

    pub fn valid(self) -> bool {
        match self {
            Self::Latest { count, .. } => (1..=MAX_ITEMS).contains(&count),
            Self::Around { item, before, after, .. } => {
                item.seq >= Seq::FIRST && before <= MAX_SIDE && after <= MAX_SIDE
            }
            Self::At { position, before, after, .. } => {
                position >= Place::FIRST && before <= MAX_SIDE && after <= MAX_SIDE
            }
        }
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    #[n(1)]
    pub reader: ReaderId,
    #[n(2)]
    pub through: Seq,
    #[n(3)]
    pub writing: Option<Writing>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    #[n(1)]
    pub through: Seq,
    #[n(2)]
    pub window: Window,
    #[n(3)]
    pub change: Change,
    /// Zero at open. Echo the move even when two visits have the same anchor and sequence.
    #[n(4)]
    pub generation: u64,
    #[n(5)]
    pub last: Place,
    #[n(6)]
    pub earlier: bool,
    #[n(7)]
    pub later: bool,
    /// `None` while it's as the last one said, and from a hub that doesn't say.
    #[n(8)]
    #[cbor(default)]
    pub waiting: Option<Waiting>,
}

/// Outstanding work anywhere in the chat. A handoff can change at the same log sequence.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waiting {
    /// Unanswered, oldest first. Any too big to send with these come once they're answered.
    #[n(1)]
    pub requests: Vec<Item>,
    /// The failed request the newest turn ended on, until anything is sent or another turn starts.
    #[n(2)]
    pub retry: Option<Seq>,
    /// Prompts in the log that still await delivery, in delivery order.
    #[n(3)]
    #[cbor(default)]
    pub sent: Vec<SentPrompt>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentPrompt {
    #[n(1)]
    pub id: ClientMessageId,
    #[n(2)]
    pub logged: Seq,
    #[n(3)]
    pub state: PromptState,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    /// Not with the worker.
    #[n(1)]
    Pending,
    #[n(2)]
    Sending,
    /// It went to the worker, and what came of it isn't known.
    #[n(3)]
    Uncertain,
}

/// Calls in a row to the same tool, which the chat shows as one line until it's opened. The whole group is here even if
/// the window cuts it, so an app never counts the calls it holds.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallGroup {
    /// Its first call, which can come before the window.
    #[n(1)]
    pub first: ItemId,
    /// The first of its calls in the window, whose row has the group's line.
    #[n(2)]
    pub head: Order,
    /// Its last call, which can come after the window. Every call from `head` to here is in the group.
    #[n(3)]
    pub last: Order,
    #[n(4)]
    pub calls: u32,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    #[n(1)]
    Writing(#[n(1)] Option<Writing>),
    /// Replace all prior membership and writing, even at an unchanged save sequence.
    #[n(2)]
    Replace {
        #[n(1)]
        newest: Vec<Item>,
        #[n(2)]
        writing: Option<Writing>,
        #[n(3)]
        complete: bool,
        /// Those with a call in the window, in order.
        #[n(4)]
        #[cbor(default)]
        groups: Vec<CallGroup>,
    },
    #[n(4)]
    Covered,
    #[n(5)]
    Missing,
    /// Complete displayed order, including current positions. Reuse the previous body for each ID absent from changed.
    #[n(6)]
    Patch {
        #[n(1)]
        order: Vec<Order>,
        #[n(2)]
        changed: Vec<Item>,
        #[n(3)]
        writing: Option<Writing>,
        #[n(4)]
        complete: bool,
        /// All of them, as in `Replace`.
        #[n(5)]
        #[cbor(default)]
        groups: Vec<CallGroup>,
    },
}

#[test]
fn a_move_keeps_the_member_and_asymmetric_counts() {
    let window = Window::Around {
        filter: Filter::Diagnostics,
        item: ItemId { seq: Seq::FIRST, member: 2 },
        before: 0,
        after: 3,
    };
    assert_eq!(rrpc::decode::<Window>(&rrpc::encode(window).unwrap()).unwrap(), window);
}

#[test]
fn jumps_accept_real_positions_and_bound_each_side_independently() {
    assert_eq!(Window::default().filter(), Filter::Conversation);
    assert!(Window::LATEST.follows());
    let latest = |count| Window::Latest { count, filter: Filter::Diagnostics };
    assert!(!latest(0).valid());
    assert!(latest(MAX_ITEMS).valid());
    assert!(!latest(MAX_ITEMS + 1).valid());
    let at = |position, before, after| Window::At { position, before, after, filter: Filter::Conversation };
    assert!(at(Place::FIRST, MAX_SIDE, MAX_SIDE).valid());
    assert!(!at(Place::default(), 0, 0).valid());
    assert!(!at(Place::FIRST, MAX_SIDE + 1, 0).valid());
    let around =
        |seq, after| Window::Around { filter: Filter::Conversation, item: ItemId { seq, member: 0 }, before: 0, after };
    assert!(!around(Seq::default(), 0).valid());
    assert!(!around(Seq::FIRST, u32::MAX).valid());
}

#[test]
fn waiting_from_a_hub_without_handoff_updates_still_names_the_request_to_retry() {
    #[rrpc::message]
    struct Older {
        #[n(1)]
        requests: Vec<Item>,
        #[n(2)]
        retry: Option<Seq>,
    }
    let retry = Some(Seq::FIRST);
    let older = rrpc::encode(Older { requests: Vec::new(), retry }).unwrap();
    assert_eq!(rrpc::decode::<Waiting>(&older).unwrap(), Waiting { retry, ..Waiting::default() });
}

#[test]
fn a_window_from_an_older_hub_says_nothing_of_calls_in_a_row() {
    #[rrpc::message]
    enum Older {
        #[n(2)]
        Replace {
            #[n(1)]
            newest: Vec<Item>,
            #[n(2)]
            writing: Option<Writing>,
            #[n(3)]
            complete: bool,
        },
    }
    let older = rrpc::encode(Older::Replace { newest: Vec::new(), writing: None, complete: true }).unwrap();
    let change = Change::Replace { newest: Vec::new(), writing: None, complete: true, groups: Vec::new() };
    assert_eq!(rrpc::decode::<Change>(&older).unwrap(), change);
}
