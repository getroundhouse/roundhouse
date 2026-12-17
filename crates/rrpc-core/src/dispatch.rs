use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Error, Operation, OperationId, Response, Result, Task};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    Never,
    Safe,
    Deduplicated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command(Retry),
    Query(Retry),
    State,
    /// A state baseline with no following updates.
    Snapshot,
    Live,
    Events(crate::Processing),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Method {
    /// Qualified by service, so unrelated services can reuse local names.
    pub name: &'static str,
    pub kind: Kind,
    pub timeout: Option<Duration>,
    pub ordered: bool,
    pub input: &'static str,
    pub output: &'static str,
}

#[derive(Clone)]
pub struct Spec {
    pub profile: Option<crate::Wire>,
    pub caller: Option<crate::Side>,
    pub direction: &'static str,
    pub methods: Vec<Method>,
    pub open_timeout: Duration,
    pub read_timeout: Duration,
}

impl Spec {
    pub fn method(&self, name: &str) -> Result<Method> {
        self.methods.iter().copied().find(|m| m.name == name).ok_or(Error::Unsupported)
    }
}

#[derive(Clone)]
pub struct Context {
    method: Method,
    open_deadline: Instant,
    deadline: Instant,
    operation: Option<Operation>,
    minimum: Option<u64>,
    watching: bool,
    incremental: bool,
}

impl Context {
    pub fn incoming(
        method: Method,
        deadline: Instant,
        id: Option<OperationId>,
        input: &[u8],
        minimum: Option<u64>,
        watching: bool,
    ) -> Result<Self> {
        if watching && method.kind == Kind::Snapshot {
            return Err(Error::Unsupported);
        }
        let deduplicated = method.kind == Kind::Command(Retry::Deduplicated);
        if deduplicated != id.is_some() {
            return Err(Error::Malformed);
        }
        if let Some(id) = &id {
            id.validate()?;
        }
        let operation = id.map(|id| Operation { id, method: method.name, input: input.to_vec() });
        Ok(Self { method, open_deadline: deadline, deadline, operation, minimum, watching, incremental: false })
    }

    /// Shorten the admission deadline without extending it beyond the original read budget.
    #[must_use]
    pub fn with_open_deadline(mut self, deadline: Instant) -> Self {
        self.open_deadline = self.open_deadline.min(deadline);
        self
    }

    #[must_use]
    pub fn with_incremental(mut self, enabled: bool) -> Self {
        self.incremental = enabled;
        self
    }

    pub fn method(&self) -> Method {
        self.method
    }

    pub fn incremental(&self) -> bool {
        self.incremental
    }

    /// Finish admission, including any typed refusal, by this time. A deferred scan
    /// can use the remaining time up to [`Self::deadline`].
    pub fn open_deadline(&self) -> Instant {
        self.open_deadline
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub fn minimum(&self) -> Option<u64> {
        self.minimum
    }

    pub fn watching(&self) -> bool {
        self.watching
    }

    pub fn operation(&self) -> Result<&Operation> {
        self.operation.as_ref().ok_or(Error::Malformed)
    }
}

/// The type of the domain fixes the key type across all participating services.
/// Use a stable name independent of module paths.
pub trait Domain {
    const NAME: &'static str;
    type Key: minicbor::Encode<()>;
}

pub fn order<D: Domain>(key: &D::Key) -> Result<Vec<u8>> {
    crate::encode((D::NAME, key))
}

type KeyFn = fn(&[u8]) -> Result<Vec<u8>>;
type Handler = Arc<dyn Fn(Context, Vec<u8>) -> Task<'static, Response> + Send + Sync>;

pub struct Router {
    pub spec: Spec,
    ordering: HashMap<&'static str, KeyFn>,
    routes: HashMap<&'static str, Handler>,
}

impl Router {
    pub fn new(spec: Spec) -> Self {
        Self { spec, ordering: HashMap::new(), routes: HashMap::new() }
    }

    pub fn ordered(&mut self, name: &'static str, key: KeyFn) {
        self.ordering.insert(name, key);
    }

    pub fn order(&self, name: &str, input: &[u8]) -> Result<Option<Vec<u8>>> {
        self.ordering.get(name).map(|key| key(input)).transpose()
    }

    pub fn register(
        &mut self,
        name: &'static str,
        handler: impl Fn(Context, Vec<u8>) -> Task<'static, Response> + Send + Sync + 'static,
    ) {
        assert!(self.routes.insert(name, Arc::new(handler)).is_none(), "duplicate service method {name}");
    }

    pub async fn dispatch(&self, name: &str, cx: Context, input: Vec<u8>) -> Result<Response> {
        self.routes.get(name).ok_or(Error::Unsupported)?(cx, input).await
    }
}
