use std::marker::PhantomData;

use rrpc::minicbor::{Decode, Decoder, Encode, Encoder, decode, encode};
use rrpc::{AdmittedEvents, Message, Result};

use crate::{Cancellation, JobsClient, Observation, Refusal};

pub trait JobKind: Send + Sync + 'static {
    const KIND: &'static str;
    type Progress: Message + Clone;
    type Result: Message + Clone;
}

pub trait HasOutput: JobKind {}
pub trait Cancellable: JobKind {}

#[rrpc::message]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    #[n(1)]
    pub id: [u8; 16],
    #[n(2)]
    pub kind: String,
}

/// A reference carries no authority. Check the stored kind and current caller
/// for every status, output and cancellation request.
#[must_use]
pub struct Job<K> {
    pub(crate) id: [u8; 16],
    pub(crate) kind: PhantomData<fn() -> K>,
}

impl<K> Copy for Job<K> {}
impl<K> Clone for Job<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K: JobKind> Default for Job<K> {
    fn default() -> Self {
        Self::new()
    }
}
impl<K: JobKind> Job<K> {
    pub fn new() -> Self {
        Self::from_id(*uuid::Uuid::new_v4().as_bytes())
    }

    pub fn from_id(id: [u8; 16]) -> Self {
        Self { id, kind: PhantomData }
    }

    pub fn run(&self) -> Run {
        Run { id: self.id, kind: K::KIND.to_owned() }
    }

    pub fn status(&self, client: &JobsClient) -> Observation<K> {
        Observation { job: *self, client: client.clone() }
    }
}

impl<K: HasOutput> Job<K> {
    pub fn output(&self, client: &JobsClient) -> AdmittedEvents<Vec<u8>, u64, Refusal> {
        client.output(self.run())
    }
}

impl<K: Cancellable> Job<K> {
    pub async fn cancel(&self, client: &JobsClient) -> Result<Cancellation> {
        client.cancel(self.run()).await
    }
}

impl<C, K: JobKind> Encode<C> for Job<K> {
    fn encode<W: encode::Write>(
        &self,
        e: &mut Encoder<W>,
        ctx: &mut C,
    ) -> std::result::Result<(), encode::Error<W::Error>> {
        self.run().encode(e, ctx)
    }
}

impl<'a, C, K: JobKind> Decode<'a, C> for Job<K> {
    fn decode(d: &mut Decoder<'a>, ctx: &mut C) -> std::result::Result<Self, decode::Error> {
        let run = Run::decode(d, ctx)?;
        if run.kind != K::KIND {
            return Err(decode::Error::message("wrong job kind"));
        }
        Ok(Self { id: run.id, kind: PhantomData })
    }
}
