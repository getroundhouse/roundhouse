//! Values too big for a command's frame. The hub holds one while its command runs, and the worker reads it from there
//! before it acts, so a caller that leaves withdraws it and the worker never has part of one.

use std::fmt;
use std::marker::PhantomData;
use std::time::Duration;

use rrpc::minicbor::{Decode, Decoder, Encode, Encoder, decode, encode};

/// 128 MiB at 6 Mbit/s takes about three minutes.
const TRANSFER: Duration = Duration::from_mins(5);

/// Names a value the hub holds on this connection.
pub struct Held<T> {
    id: u64,
    value: PhantomData<fn() -> T>,
}

impl<T> Held<T> {
    pub fn new(id: u64) -> Self {
        Self { id, value: PhantomData }
    }

    pub fn id(&self) -> u64 {
        self.id
    }
}

impl<T> Clone for Held<T> {
    fn clone(&self) -> Self {
        Self::new(self.id)
    }
}

impl<T> PartialEq for Held<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> fmt::Debug for Held<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Held({})", self.id)
    }
}

impl<C, T> Encode<C> for Held<T> {
    fn encode<W: encode::Write>(&self, e: &mut Encoder<W>, ctx: &mut C) -> Result<(), encode::Error<W::Error>> {
        self.id.encode(e, ctx)
    }
}

impl<'a, C, T> Decode<'a, C> for Held<T> {
    fn decode(d: &mut Decoder<'a>, ctx: &mut C) -> Result<Self, decode::Error> {
        u64::decode(d, ctx).map(Self::new)
    }
}

/// The value, encoded as an rRPC message.
#[rrpc::message(transparent)]
#[derive(Clone)]
pub struct HeldBytes(#[cbor(with = "rrpc::minicbor::bytes")] pub Vec<u8>);

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotHeld {
    /// The command it was for has lost its caller, or came on another connection.
    #[n(1)]
    Withdrawn,
}

#[rrpc::service]
pub trait HeldFiles {
    #[subscription(read_timeout = TRANSFER)]
    fn read(id: u64) -> Admission<Snapshot<HeldBytes>, NotHeld>;
}
