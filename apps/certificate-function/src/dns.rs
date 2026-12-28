use public_address::HubName;
use serde::{Deserialize, Serialize};

/// The zone hubs' names are in.
pub trait Dns: Sync {
    /// Sets each record, in place of any with its name and type.
    fn set(&self, records: Vec<Record>) -> impl Future<Output = anyhow::Result<ChangeId>> + Send;

    /// Whether every one of the zone's servers answers with the change.
    fn is_everywhere(&self, change: &ChangeId) -> impl Future<Output = anyhow::Result<bool>> + Send;

    /// Deletes every record at the hub's name and under it.
    fn remove(&self, hub: HubName) -> impl Future<Output = anyhow::Result<()>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Cname(String),
    /// Texts of letters, digits and punctuation, without a quote or a backslash.
    Txt(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChangeId(pub String);
