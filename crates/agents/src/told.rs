//! What each adapter sends as separate text blocks in front of a prompt, in this order, so the prompt stays as it was
//! written or said.

use protocol::prompt::Prompt;

/// The prompt's hidden context, such as which chat sent it, then how to talk, for a spoken one.
pub(crate) fn before<'a, F>(prompt: &Prompt<F>, hidden_context: Option<&'a str>) -> impl Iterator<Item = &'a str> {
    hidden_context.into_iter().chain(crate::spoken::how_to_talk(prompt))
}
