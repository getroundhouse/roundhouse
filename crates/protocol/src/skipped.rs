//! What a field's form leaves out, as serde's `skip_serializing_if` asks, which passes a reference.

/// A count of nothing.
pub(crate) fn is_zero<T: Default + PartialEq>(count: &T) -> bool {
    *count == T::default()
}
