use serde::{Deserialize, Serialize};

/// How full the agent's context is, as of its newest report, which stays true while it's idle or gone, since only a
/// turn changes it.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ContextUsage {
    #[n(1)]
    pub used_tokens: u64,
    /// It can be less than its model holds, when something such as a setting makes it smaller.
    #[n(2)]
    pub max_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub model_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub max_set_by: Option<MaxSetBy>,
    /// In the agent's own words and order. Only the used parts add up to `used_tokens`.
    #[serde(default)]
    #[n(5)]
    pub parts: Vec<ContextPart>,
}

/// A setting can ask for more than the model holds, and then it's still the one that set it, so only
/// [`ContextUsage::model_tokens`] says whether the context is smaller than its model's.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MaxSetBy {
    #[n(1)]
    Model,
    #[n(2)]
    Settings,
    #[n(3)]
    Environment,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ContextPart {
    #[n(1)]
    pub name: String,
    #[n(2)]
    pub tokens: u64,
    #[serde(default)]
    #[n(3)]
    pub kind: ContextPartKind,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContextPartKind {
    #[n(1)]
    Used,
    /// Loaded into the context only when the agent needs it, as some tools are.
    #[n(2)]
    Deferred,
    /// Room the agent keeps back, such as for shrinking the conversation once it's full.
    #[n(3)]
    Buffer,
    #[n(4)]
    Free,
    /// One this build doesn't know, or one the agent didn't say.
    #[default]
    #[serde(other)]
    #[n(5)]
    Unknown,
}

impl ContextUsage {
    /// From 0 to 1, and 0 for a context that says it holds nothing.
    pub fn used_fraction(&self) -> f32 {
        fraction(self.used_tokens, self.max_tokens)
    }

    pub fn model_holds_more(&self) -> Option<u64> {
        self.model_tokens.filter(|&model| model > self.max_tokens)
    }

    pub fn fraction(&self, tokens: u64) -> f32 {
        fraction(tokens, self.max_tokens)
    }

    pub fn tokens_of(&self, kind: ContextPartKind) -> u64 {
        // Counts from another program, so they stop at the most there is rather than wrap.
        self.parts.iter().filter(|part| part.kind == kind).fold(0, |all, part| all.saturating_add(part.tokens))
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a share of a context, drawn to a tenth of a percent, which a token count in the millions keeps"
)]
fn fraction(tokens: u64, of: u64) -> f32 {
    if of == 0 {
        return 0.0;
    }
    (tokens as f64 / of as f64).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(used_tokens: u64, max_tokens: u64) -> ContextUsage {
        ContextUsage { used_tokens, max_tokens, model_tokens: None, max_set_by: None, parts: Vec::new() }
    }

    #[test]
    fn a_share_is_of_the_most_the_context_holds() {
        let context = context(313_500, 500_000);

        assert!((context.used_fraction() - 0.627).abs() < 1e-6);
        assert!((context.fraction(298_500) - 0.597).abs() < 1e-6);
    }

    #[test]
    fn the_model_holds_more_only_when_its_more_than_the_context_does() {
        let of_a_model = |model_tokens| ContextUsage { model_tokens, ..context(10, 500_000) };

        assert_eq!(of_a_model(Some(1_000_000)).model_holds_more(), Some(1_000_000));
        assert_eq!(of_a_model(Some(500_000)).model_holds_more(), None, "as much as the context");
        assert_eq!(of_a_model(Some(200_000)).model_holds_more(), None, "less, which the context can't be");
        assert_eq!(of_a_model(None).model_holds_more(), None, "nobody said");
    }

    #[test]
    fn what_set_the_most_reads_even_from_a_newer_peer_and_whats_unsaid_is_left_out() {
        let set_by = |by: &str| serde_json::from_str::<MaxSetBy>(&format!("\"{by}\"")).unwrap();
        assert_eq!(set_by("settings"), MaxSetBy::Settings);
        assert_eq!(set_by("a_newer_one"), MaxSetBy::Unknown);

        let unsaid = serde_json::to_string(&context(5, 10)).unwrap();
        assert!(!unsaid.contains("model_tokens") && !unsaid.contains("max_set_by"), "{unsaid}");
    }

    #[test]
    fn the_parts_of_one_kind_are_counted_together() {
        let part = |tokens, kind| ContextPart { name: "Part".to_string(), tokens, kind };
        let mut context = context(10, 100);
        context.parts =
            vec![part(4, ContextPartKind::Used), part(20, ContextPartKind::Buffer), part(13, ContextPartKind::Buffer)];

        assert_eq!(context.tokens_of(ContextPartKind::Buffer), 33);
        assert_eq!(context.tokens_of(ContextPartKind::Free), 0);
    }

    #[test]
    fn a_context_that_holds_nothing_or_less_than_it_uses_still_has_a_share() {
        assert!(context(10, 0).used_fraction().abs() < f32::EPSILON);
        assert!((context(600, 500).used_fraction() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_report_with_no_parts_still_reads_and_so_does_a_part_of_no_kind_or_a_newer_one() {
        let read: ContextUsage = serde_json::from_str(r#"{"used_tokens":5,"max_tokens":10}"#).unwrap();
        assert_eq!(read, context(5, 10));

        let parts = r#"[{"name":"a","tokens":1},{"name":"b","tokens":2,"kind":"borrowed"},{"name":"c","tokens":3,"kind":"free"}]"#;
        let parts: Vec<ContextPart> = serde_json::from_str(parts).unwrap();
        let kinds: Vec<_> = parts.iter().map(|part| part.kind).collect();
        assert_eq!(kinds, [ContextPartKind::Unknown, ContextPartKind::Unknown, ContextPartKind::Free]);
    }
}
