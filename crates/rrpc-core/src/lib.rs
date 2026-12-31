#![warn(clippy::wildcard_enum_match_arm)]

mod answer;
mod call;
mod codec;
mod dispatch;
mod error;
mod events;
mod feed;
mod pending;
mod processing;
mod profile;
mod replay;
mod reply;
mod subscription;

pub use answer::{Completion, HandlerResult};
pub use call::{Call, Client, Command, Link, Query, Request, Task};
pub use codec::{Message, decode, encode};
pub use dispatch::{Context, Domain, Kind, Method, Rest, Router, Spec, order};
pub use error::{Error, Result};
pub use events::{Cursor, Event, EventPolicy, History, Processing, SourceId, Topic};
pub use feed::{Acknowledge, Feed, FeedSource, Outgoing, Response, Source};
pub use minicbor;
pub use pending::{CommandReply, Pending, PendingQuery, QueryTask};
pub use processing::{AdmittedProcessing, ProcessedWatch, ProcessingError, ProcessingRead, Processor};
pub use profile::{Profile, Side, Wire, protocol_id};
pub use replay::{AdmittedEvents, EventFeed, EventRead, EventWatch};
pub use reply::AtRevision;
pub use subscription::{
    Admission, AdmittedRead, Apply, Change, Delivery, Generation, Incoming, Opening, Read, Update, Updates, Watch,
};
