use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Instant;

use crate::{Error, Message, Method, Opening, OperationId, Reply, Result, Spec, decode};

pub type Task<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// The link supplies randomness and a clock. Wire-only consumers need neither.
pub trait Link: Send + Sync + 'static {
    fn identity(&self, key: Option<Vec<u8>>) -> Result<OperationId>;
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

    pub async fn call<T: Message>(&self, request: Request) -> Result<Reply<T>> {
        let Opening::Reply(bytes) = self.link.exchange(request).await? else {
            return Err(Error::Malformed);
        };
        decode(&bytes)
    }
}

#[must_use]
pub struct Prepared<T> {
    client: Client,
    request: Request,
    id: OperationId,
    marker: PhantomData<fn() -> T>,
}

impl<T: Message> Prepared<T> {
    pub fn new(client: Client, request: Request, id: OperationId) -> Result<Self> {
        id.validate()?;
        Ok(Self { client, request, id, marker: PhantomData })
    }

    pub fn id(&self) -> &OperationId {
        &self.id
    }

    pub async fn send(&self) -> Result<Reply<T>> {
        self.id.validate()?;
        let mut request = self.request.clone();
        request.id = Some(self.id.clone());
        self.client.call(request).await
    }
}
