use std::future::IntoFuture;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Instant;

use crate::{Error, Kind, Message, Method, Opening, OperationId, Pending, Reply, Result, Retry, Spec, decode};

pub type Task<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// The link supplies randomness and a clock. Wire-only consumers need neither.
pub trait Link: Send + Sync + 'static {
    fn identity(&self, key: Option<Vec<u8>>) -> Result<OperationId>;
    /// On success the link owns the exchange, including its deadline and capacity.
    /// On error nothing was sent. Never retry on behalf of the caller.
    fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>>;
    fn exchange(&self, request: Request) -> Task<'_, Opening>;
}

#[derive(Clone)]
pub struct Request {
    pub spec: Arc<Spec>,
    pub method: Method,
    pub input: Vec<u8>,
    pub id: Option<OperationId>,
    pub minimum: Option<u64>,
    pub watching: bool,
    pub deadline: Option<Instant>,
    pub processing: Option<crate::Processor>,
    pub order: Option<Vec<u8>>,
}

#[derive(Clone)]
pub struct Client {
    pub(crate) link: Arc<dyn Link>,
    spec: Arc<Spec>,
    deadline: Option<Instant>,
}

impl Client {
    pub fn new(spec: Spec, link: impl Link) -> Self {
        Self { link: Arc::new(link), spec: Arc::new(spec), deadline: None }
    }

    /// Cap all pending work, including nested calls and retries within this wait.
    #[must_use]
    pub fn until(mut self, deadline: Instant) -> Self {
        self.deadline = Some(self.deadline.map_or(deadline, |d| d.min(deadline)));
        self
    }

    pub fn identity(&self, key: Option<Vec<u8>>) -> Result<OperationId> {
        self.link.identity(key)
    }

    pub fn request(&self, name: &str, input: Vec<u8>, order: Option<Vec<u8>>) -> Result<Request> {
        Ok(Request {
            spec: self.spec.clone(),
            method: self.spec.method(name)?,
            input,
            id: None,
            minimum: None,
            watching: false,
            deadline: self.deadline,
            processing: None,
            order,
        })
    }
}

impl AsRef<Client> for Client {
    fn as_ref(&self) -> &Client {
        self
    }
}

/// Inert until enqueued or first polled. The wire always carries the full reply.
#[must_use]
pub struct Call<T, Output = T> {
    client: Client,
    pub(crate) request: Result<Request>,
    key: Option<Vec<u8>>,
    select: fn(Reply<T>) -> Output,
}

impl<T: Message> Call<T> {
    #[doc(hidden)]
    pub fn new(client: Client, request: Result<Request>) -> Self {
        Self { client, request, key: None, select: |reply| reply.value }
    }

    #[doc(hidden)]
    pub fn keyed(mut self, key: Result<Vec<u8>>) -> Self {
        match key {
            Ok(key) => self.key = Some(key),
            Err(error) => self.request = Err(error),
        }
        self
    }

    pub fn with_reply(self) -> Call<T, Reply<T>> {
        Call { client: self.client, request: self.request, key: self.key, select: std::convert::identity }
    }
}

impl<T: Message, O: Send + 'static> Call<T, O> {
    pub fn until(mut self, cap: Instant) -> Self {
        if let Ok(request) = &mut self.request {
            request.deadline = Some(request.deadline.map_or(cap, |d| d.min(cap)));
        }
        self
    }

    pub(crate) fn submit(self) -> Result<Pending<Vec<u8>>> {
        let mut request = self.request?;
        if request.id.is_none() && request.method.kind == Kind::Command(Retry::Deduplicated) {
            request.id = Some(self.client.identity(self.key)?);
        }
        if let Some(id) = &request.id {
            id.validate()?;
        }
        self.client.link.enqueue(request)
    }

    /// Reserve connection, budget, capacity and order now, even from a synchronous producer.
    pub fn enqueue(self) -> Result<Pending<O>> {
        let select = self.select;
        Ok(self.submit()?.map(move |bytes| decode(&bytes).map(select)))
    }
}

impl<T: Message, O: Send + 'static> IntoFuture for Call<T, O> {
    type IntoFuture = Task<'static, O>;
    type Output = Result<O>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move { self.enqueue()?.await })
    }
}

/// Exact bytes and operation identity, independent of the original session and wait.
#[must_use]
pub struct Prepared<T> {
    request: Request,
    id: OperationId,
    marker: PhantomData<fn() -> T>,
}

impl<T: Message> Prepared<T> {
    #[doc(hidden)]
    pub fn new(request: Request, id: OperationId) -> Result<Self> {
        id.validate()?;
        Ok(Self { request, id, marker: PhantomData })
    }

    pub fn id(&self) -> &OperationId {
        &self.id
    }

    /// Reauthorize the caller and target first. Use the same absolute deadline for retries
    /// within a wait. A separate wait can supply a new deadline.
    pub fn send_on(&self, destination: &impl AsRef<Client>) -> Call<T> {
        let client = destination.as_ref();
        let original = &self.request;
        let request = if original.spec.profile == client.spec.profile
            && original.spec.caller == client.spec.caller
            && original.spec.direction == client.spec.direction
            && client.spec.method(original.method.name) == Ok(original.method)
        {
            let mut request = original.clone();
            request.spec = client.spec.clone();
            request.id = Some(self.id.clone());
            request.deadline = client.deadline;
            Ok(request)
        } else {
            Err(Error::Incompatible)
        };
        Call::new(client.clone(), request)
    }
}
