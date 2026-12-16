#![warn(clippy::wildcard_enum_match_arm)]

mod call;
mod codec;
mod dispatch;
mod error;
mod events;
mod processing;
mod receipt;
mod replay;
mod subscription;

pub use call::{Client, Link, Prepared, Request, Task};
pub use codec::{Message, decode, encode};
pub use dispatch::{Context, Domain, Kind, Method, Retry, Router, Spec, order};
pub use error::{Error, Result};
pub use events::{Cursor, Event, EventPolicy, Handling, History, Inbox, Processing, SourceId, Step};
pub use minicbor;
pub use processing::{AdmittedProcessing, ProcessedWatch, ProcessingRead, Processor};
pub use receipt::{Operation, OperationId, RETENTION, Receipt, Reply, Transaction};
pub use replay::{AdmittedEvents, EventFeed, EventRead, EventWatch};
pub use subscription::{
    Admission, AdmittedRead, Change, Delivery, Feed, Incoming, Opening, Read, Response, Source, Update, Watch,
};
