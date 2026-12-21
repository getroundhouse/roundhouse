use serde::{Deserialize, Serialize};

/// Summed over the requests made. A request's input is in one of three parts: read fresh, read from the cache, or
/// written to the cache.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenUsage {
    #[n(1)]
    pub input_tokens: u64,
    /// Their thinking included.
    #[n(2)]
    pub output_tokens: u64,
    #[n(3)]
    pub cache_read_tokens: u64,
    #[n(4)]
    pub cache_write_tokens: u64,
}

impl std::ops::Add for TokenUsage {
    type Output = TokenUsage;

    fn add(self, other: TokenUsage) -> TokenUsage {
        TokenUsage {
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
            cache_read_tokens: self.cache_read_tokens.saturating_add(other.cache_read_tokens),
            cache_write_tokens: self.cache_write_tokens.saturating_add(other.cache_write_tokens),
        }
    }
}
