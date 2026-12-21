use crate::tail::Tail;

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writing {
    #[n(1)]
    pub tail: Tail,
    /// Older unsaved text fell outside this snapshot. Saved items replace the preview.
    #[n(2)]
    pub partial: bool,
}

impl Writing {
    // Reserve space for history in the same update.
    pub const MAX_BYTES: usize = 256 * 1024;

    pub fn new(mut tail: Tail) -> Self {
        let mut left = Self::MAX_BYTES / 2;
        let mut partial = false;
        for message in tail.messages.iter_mut().rev() {
            for block in message.blocks.iter_mut().rev() {
                let start = block.text.ceil_char_boundary(block.text.len().saturating_sub(left));
                partial |= start > 0;
                if start > 0 {
                    block.text = block.text.split_off(start);
                }
                left -= block.text.len();
            }
        }
        let mut writing = Self { tail, partial };
        while !rrpc::encode(&writing).is_ok_and(|encoded| encoded.len() <= Self::MAX_BYTES) {
            let tail = &mut writing.tail;
            writing.partial = true;
            if tail.messages.is_empty() {
                *tail = Tail::default();
                break;
            }
            tail.messages.drain(..tail.messages.len().div_ceil(2));
        }
        writing
    }
}
