/// In milliseconds by the clock of the device it was typed on, as `SessionDraft` says. Apart from the draft, since a
/// composer emptied by sending was typed then too. NULL for a draft kept before it. No record shows it, so the trigger
/// doesn't name it.
pub(super) const DRAFT_TYPED_AT: &str = r"
    ALTER TABLE sessions ADD COLUMN draft_typed_at_ms INTEGER;
";
