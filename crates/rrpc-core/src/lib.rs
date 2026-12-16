#![warn(clippy::wildcard_enum_match_arm)]

mod answer;
mod call;
mod codec;
mod dispatch;
mod error;
mod events;
mod pending;
mod processing;
mod profile;
mod receipt;
mod replay;
mod subscription;

pub use answer::{Completion, HandlerResult};
pub use call::{Call, Client, Link, Prepared, Request, Task};
pub use codec::{Message, decode, encode};
pub use dispatch::{Context, Domain, Kind, Method, Retry, Router, Spec, order};
pub use error::{Error, Result};
pub use events::{Cursor, Event, EventPolicy, Handling, History, Inbox, Processing, SourceId, Step};
pub use minicbor;
pub use pending::Pending;
pub use processing::{AdmittedProcessing, ProcessedWatch, ProcessingRead, Processor};
pub use profile::{Direction, Profile, Side, Wire};
pub use receipt::{Operation, OperationId, RETENTION, Receipt, Reply, Transaction};
pub use replay::{AdmittedEvents, EventFeed, EventRead, EventWatch};
pub use subscription::{
    Admission, AdmittedRead, Apply, Change, Delivery, Feed, Generation, Incoming, Opening, Read, Response, Source,
    Update, Updates, Watch,
};
