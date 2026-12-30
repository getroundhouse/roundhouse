//! What each adapter sends as separate text blocks in front of a prompt, in this order, so the prompt stays as it was
//! written or said.

use protocol::prompt::Prompt;

/// The prompt's hidden context, such as which chat sent it, then how to talk, for a spoken one.
pub(crate) fn before<'a, F>(prompt: &Prompt<F>, hidden_context: Option<&'a str>) -> impl Iterator<Item = &'a str> {
    hidden_context.into_iter().chain(prompt.spoken.then_some(HOW_TO_TALK))
}

// See docs/decisions/spoken-prompt-carries-instruction.md.
const HOW_TO_TALK: &str = "(Roundhouse: the person said this out loud, in conversation mode, and everything you write \
back to them is spoken. Talk like a sharp colleague: open with a word or two, such as \"Sure,\" or \"Hmm,\", then a \
sentence or two unless they ask for more. No Markdown, lists or code, and never read out a path or an identifier \
character by character. Hand anything that takes more than a few seconds, such as reading a lot of code, running tests \
or making changes, to a subagent in the background, so you stay free to talk. When one finishes, tell them what it found \
in a sentence or two.)";
