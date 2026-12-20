//! RNN-T beam search over [`Transducer`] and [`HintGraph`]. It keeps the best unboosted acoustic path while hint
//! prefixes are provisional, and live, gives only the prefix every active beam agrees on.

mod beam;
mod encoded;

pub(super) use beam::{Decoder, Token};
#[cfg(test)]
use beam::{MAX_LIVE_LAG, MOST_A_STEP};
pub(super) use encoded::Encoded;

#[cfg(test)]
mod tests;
