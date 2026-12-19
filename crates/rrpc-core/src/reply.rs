use minicbor::{Decode, Encode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Encode, Decode)]
#[cbor(map)]
pub struct AtRevision<T> {
    #[n(1)]
    pub value: T,
    #[n(2)]
    pub revision: u64,
}
