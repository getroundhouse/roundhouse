use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::{Error, Response, Result, Task};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    Query,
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
    minimum: Option<u64>,
    watching: bool,
    incremental: bool,
}

impl Context {
    pub fn incoming(method: Method, deadline: Instant, minimum: Option<u64>, watching: bool) -> Result<Self> {
        if watching && method.kind == Kind::Snapshot {
            return Err(Error::Unsupported);
        }
        Ok(Self { method, open_deadline: deadline, deadline, minimum, watching, incremental: false })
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
    rest: Option<Arc<OnceLock<Router>>>,
}

/// Serves the services its router left out, once the host can answer them.
#[must_use]
pub struct Rest(Arc<OnceLock<Router>>);

impl Rest {
    pub fn serve(self, router: Router) {
        // Serving takes the only `Rest`, so nothing has been served yet.
        let _ = self.0.set(router);
    }
}

impl Router {
    pub fn new(spec: Spec) -> Self {
        Self { spec, ordering: HashMap::new(), routes: HashMap::new(), rest: None }
    }

    /// Answer the services registered so far while the host gets ready to answer the others. Until it serves those,
    /// calls to them are refused with [`Error::Unavailable`] and never start.
    pub fn rest_later(mut self) -> (Self, Rest) {
        let rest = Arc::default();
        self.rest = Some(Arc::clone(&rest));
        (self, Rest(rest))
    }

    /// A router can serve only part of its spec.
    fn serving(&self, name: &str) -> Result<&Self> {
        if self.routes.contains_key(name) {
            return Ok(self);
        }
        let rest = self.rest.as_ref().ok_or(Error::Unsupported)?;
        rest.get().ok_or(Error::Unavailable)?.serving(name)
    }

    pub fn ordered(&mut self, name: &'static str, key: KeyFn) {
        self.ordering.insert(name, key);
    }

    pub fn order(&self, name: &str, input: &[u8]) -> Result<Option<Vec<u8>>> {
        // Refuse the call before the pipeline mistakes a missing service for an unordered method on an ordered stream.
        self.serving(name)?.ordering.get(name).map(|key| key(input)).transpose()
    }

    pub fn register(
        &mut self,
        name: &'static str,
        handler: impl Fn(Context, Vec<u8>) -> Task<'static, Response> + Send + Sync + 'static,
    ) {
        assert!(self.routes.insert(name, Arc::new(handler)).is_none(), "duplicate service method {name}");
    }

    pub async fn dispatch(&self, name: &str, cx: Context, input: Vec<u8>) -> Result<Response> {
        self.serving(name)?.routes.get(name).ok_or(Error::Unsupported)?(cx, input).await
    }
}
