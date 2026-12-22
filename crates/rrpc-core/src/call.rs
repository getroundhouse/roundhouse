use std::future::IntoFuture;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Instant;

use crate::{Error, Kind, Message, Method, Opening, Pending, Result, Spec};

pub type Task<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait Link: Send + Sync + 'static {
    /// On success the link owns admission, deadline and capacity. On error nothing was sent.
    /// Never retry on behalf of the caller. Dropping the returned handle cancels an independent
    /// query. Admitted commands keep running until reply, failure, timeout or disconnect.
    fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>>;
    fn exchange(&self, request: Request) -> Task<'_, Opening>;
}

#[derive(Clone)]
pub struct Request {
    pub spec: Arc<Spec>,
    pub method: Method,
    pub input: Vec<u8>,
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

    /// Cap all pending work, including nested calls within this wait.
    #[must_use]
    pub fn until(mut self, deadline: Instant) -> Self {
        self.deadline = Some(self.deadline.map_or(deadline, |d| d.min(deadline)));
        self
    }

    pub fn request(&self, name: &str, input: Vec<u8>, order: Option<Vec<u8>>) -> Result<Request> {
        Ok(Request {
            spec: self.spec.clone(),
            method: self.spec.method(name)?,
            input,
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

pub enum Caller {}
pub enum Connection {}

/// Dropping an admitted independent query cancels it and releases its local call permit.
pub type Query<T> = Call<T, Caller>;

/// Admission hands the attempt to the connection. Dropping the reply ends observation.
pub type Command<T> = Call<T, Connection>;

/// Inert until enqueued or first polled. Only the two generated call kinds have constructors.
#[must_use]
pub struct Call<T, Owner> {
    client: Client,
    pub(crate) request: Result<Request>,
    marker: PhantomData<fn() -> (T, Owner)>,
}

impl<T: Message> Query<T> {
    #[doc(hidden)]
    pub fn new(client: Client, request: Result<Request>) -> Self {
        Self::checked(client, request, Kind::Query)
    }
}

impl<T: Message> Command<T> {
    #[doc(hidden)]
    pub fn new(client: Client, request: Result<Request>) -> Self {
        Self::checked(client, request, Kind::Command)
    }
}

impl<T: Message, Owner> Call<T, Owner> {
    fn checked(client: Client, request: Result<Request>, kind: Kind) -> Self {
        let request = request.and_then(|request| {
            if request.method.kind != kind {
                return Err(Error::Unsupported);
            }
            Ok(request)
        });
        Self { client, request, marker: PhantomData }
    }

    pub fn method(&self) -> Result<&Method> {
        self.request.as_ref().map(|request| &request.method).map_err(|error| *error)
    }

    pub fn until(mut self, cap: Instant) -> Self {
        if let Ok(request) = &mut self.request {
            request.deadline = Some(request.deadline.map_or(cap, |d| d.min(cap)));
        }
        self
    }

    pub(crate) fn for_dispatch(self) -> Call<T, ()> {
        Call { client: self.client, request: self.request, marker: PhantomData }
    }

    pub(crate) fn submit(self) -> Result<Pending<Vec<u8>>> {
        self.client.link.enqueue(self.request?)
    }

    /// Reserve connection, budget, capacity and order now, even from a synchronous producer.
    pub fn enqueue(self) -> Result<Pending<T, Owner>> {
        Ok(self.submit()?.decode())
    }
}

impl<T: Message, Owner: 'static> IntoFuture for Call<T, Owner> {
    type IntoFuture = Task<'static, T>;
    type Output = Result<T>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move { self.enqueue()?.await })
    }
}
