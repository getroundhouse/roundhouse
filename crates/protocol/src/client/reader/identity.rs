use crate::model::{Place, Seq, SessionId, SubagentId};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct Document {
    #[n(1)]
    pub chat: SessionId,
    #[n(2)]
    pub child: Option<SubagentId>,
}

/// Scoped to one document. A block keeps its original zero-based index within its event.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct ItemId {
    #[n(1)]
    pub seq: Seq,
    #[n(2)]
    pub member: u32,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct Order {
    #[n(1)]
    pub position: Place,
    #[n(2)]
    pub id: ItemId,
}
