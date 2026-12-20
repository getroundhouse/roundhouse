use serde::{Deserialize, Serialize};

/// A browser context, as Chrome calls it: cookies and storage kept in memory, apart from every other context's.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContextId(pub String);

/// A target, as Chrome calls what it runs, such as a tab.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TargetId(pub String);
