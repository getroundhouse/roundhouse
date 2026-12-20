use std::marker::PhantomData;

use rrpc::minicbor::{Decode, Decoder, Encode, Encoder, decode, encode};

/// Kinds must explicitly opt in to opening immutable snapshots before hashing.
pub trait Blob: Send + Sync + 'static {
    const KIND: &'static str;
    const DEFERRED_DIGEST: bool = false;
}

pub type Digest = [u8; 32];

#[rrpc::message]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verification {
    #[n(1)]
    Known(#[n(1)] Digest),
    #[n(2)]
    OnDownload,
}

#[rrpc::message]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    #[n(1)]
    pub issuer: [u8; 16],
    #[n(2)]
    pub id: [u8; 16],
    #[n(3)]
    pub kind: String,
    #[n(4)]
    pub size: u64,
    #[n(5)]
    pub verification: Verification,
}

#[must_use]
pub struct Transfer<T> {
    identity: Identity,
    kind: PhantomData<fn() -> T>,
}

impl<T> Clone for Transfer<T> {
    fn clone(&self) -> Self {
        Self { identity: self.identity.clone(), kind: PhantomData }
    }
}

impl<T: Blob> Transfer<T> {
    pub fn bind(identity: Identity) -> rrpc::Result<Self> {
        if identity.kind != T::KIND || (!T::DEFERRED_DIGEST && identity.verification == Verification::OnDownload) {
            return Err(rrpc::Error::Malformed);
        }
        Ok(Self { identity, kind: PhantomData })
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }
}

impl<C, T: Blob> Encode<C> for Transfer<T> {
    fn encode<W: encode::Write>(&self, e: &mut Encoder<W>, ctx: &mut C) -> Result<(), encode::Error<W::Error>> {
        self.identity.encode(e, ctx)
    }
}

impl<'a, C, T: Blob> Decode<'a, C> for Transfer<T> {
    fn decode(d: &mut Decoder<'a>, ctx: &mut C) -> Result<Self, decode::Error> {
        Self::bind(Identity::decode(d, ctx)?).map_err(|_| decode::Error::message("incompatible transfer"))
    }
}
