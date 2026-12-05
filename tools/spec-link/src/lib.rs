//! `#[spec(file, rule)]`, which names the rule in `docs/spec/` that a test holds, as `docs/standards/testing.md`
//! says. The build fails when the file has no such rule, so rewording a rule's lead names every test that held it.

#![warn(clippy::wildcard_enum_match_arm)]

mod link;
mod rules;

use proc_macro::TokenStream;

/// Names the rule the test it's on holds: the rule's file in `docs/spec/`, such as `"chats.md"`, and the slug of
/// its bold lead, such as `"a-command-s-title-is-what-the-agent-said-it-s-doing"`. The test is left as it is, and
/// is built again whenever the file changes. A test that holds several rules has an attribute for each. A third
/// argument, `unconfirmed`, says the test holds a choice an agent made that the owner hasn't confirmed.
#[proc_macro_attribute]
pub fn spec(args: TokenStream, item: TokenStream) -> TokenStream {
    link::expand(args.into(), item.into()).into()
}
