use protocol::capability::Capabilities;
use protocol::capability::context::Keeping;
use protocol::model::QueuedCompaction;
use protocol::prompt::{Prompt, PromptFrom};

/// `Some` when the person typed `/compact` with no files, to an agent that compacts when asked. One said out loud is a
/// prompt, since it was talked, not typed.
pub(crate) fn read_as_compaction<F>(
    prompt: &Prompt<F>,
    from: &PromptFrom,
    claims: Option<&Capabilities>,
) -> Option<QueuedCompaction> {
    claims?.context.compaction.as_ref()?;
    if !from.is_person() || !prompt.files.is_empty() || prompt.spoken {
        return None;
    }
    let rest = after_compact(&prompt.text)?;
    Some(compaction(Some(rest), claims))
}

/// What follows `/compact`, empty for a bare one.
fn after_compact(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix("/compact")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// Both the button and `/compact` record only instructions the agent can use.
pub(crate) fn compaction(keeping: Option<&str>, claims: Option<&Capabilities>) -> QueuedCompaction {
    let reads = claims.and_then(|c| c.context.compaction.as_ref()).is_some_and(|c| c.keeping == Keeping::Read);
    let keeping = keeping.map(str::trim).filter(|text| reads && !text.is_empty()).map(str::to_owned);
    QueuedCompaction { keeping }
}

#[cfg(test)]
mod tests {
    use protocol::capability::context::Compaction;
    use protocol::model::QueuedCompaction;
    use protocol::prompt::{Prompt, PromptFrom};

    use super::{Capabilities, Keeping, after_compact, compaction, read_as_compaction};

    fn compacts(keeping: Keeping) -> Capabilities {
        let mut claims = Capabilities::default();
        claims.context.compaction = Some(Compaction { keeping });
        claims
    }

    #[test]
    fn what_to_keep_goes_only_to_an_agent_that_reads_it() {
        let kept = |claims: &Capabilities| compaction(Some("  Keep the API design\n"), Some(claims)).keeping;

        assert_eq!(kept(&compacts(Keeping::Read)).as_deref(), Some("Keep the API design"));
        assert_eq!(compaction(Some(" \n "), Some(&compacts(Keeping::Read))).keeping, None);
        assert_eq!(kept(&compacts(Keeping::Ignored)), None, "as Codex doesn't");
        assert_eq!(kept(&compacts(Keeping::Unknown)), None, "from a newer peer");
        assert_eq!(kept(&Capabilities::default()), None);
    }

    #[test]
    fn only_what_is_compact_asks_and_what_follows_it_is_what_to_keep() {
        assert_eq!(after_compact("/compact"), Some(""));
        assert_eq!(after_compact("  /compact  \n"), Some(""), "around it, it's still bare");
        assert_eq!(after_compact("/compact Keep the API design"), Some("Keep the API design"));
        assert_eq!(after_compact("/compact\nKeep the API design"), Some("Keep the API design"));
        assert_eq!(after_compact("/compactly"), None, "another word");
        assert_eq!(after_compact("Please /compact"), None, "said in passing");
    }

    #[test]
    fn a_compaction_is_a_compact_the_person_typed_with_no_files_for_an_agent_that_compacts_when_asked() {
        let claims = compacts(Keeping::Read);
        let read = |prompt: &Prompt<u8>, from: &PromptFrom| read_as_compaction(prompt, from, Some(&claims));
        let person = PromptFrom::Person;
        let keeping = |words: &str| Some(QueuedCompaction { keeping: Some(words.into()) });

        assert_eq!(read(&Prompt::new("/compact The API"), &person), keeping("The API"));
        assert_eq!(read(&Prompt::new(" /compact "), &person), Some(QueuedCompaction { keeping: None }));
        assert_eq!(read(&Prompt::new("Compact it"), &person), None);
        assert_eq!(read(&Prompt::carrying("/compact", vec![1]), &person), None, "it carries a file");
        assert_eq!(read(&Prompt::new("/compact").said_out_loud(), &person), None, "it was said out loud");
        assert_eq!(read(&Prompt::new("/compact"), &PromptFrom::Unknown), None, "the hub wrote it");
        let ignored =
            read_as_compaction(&Prompt::<u8>::new("/compact The API"), &person, Some(&compacts(Keeping::Ignored)));
        assert_eq!(ignored, Some(QueuedCompaction { keeping: None }), "as Codex doesn't read what to keep");
        assert_eq!(read_as_compaction(&Prompt::<u8>::new("/compact"), &person, Some(&Capabilities::default())), None);
        assert_eq!(read_as_compaction(&Prompt::<u8>::new("/compact"), &person, None), None, "nothing says it does");
    }
}
