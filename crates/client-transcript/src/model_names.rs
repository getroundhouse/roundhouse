use protocol::model::ModelName;

/// Model names in the turn card and its matching line in the chat.
pub(crate) fn turn_model_name(model: &ModelName) -> String {
    model.as_str().strip_prefix("gpt-").and_then(gpt_name).unwrap_or_else(|| model_name(model))
}

fn gpt_name(rest: &str) -> Option<String> {
    let mut parts = rest.split('-');
    let version = parts.next()?;
    if !version.split('.').all(|part| (1..=2).contains(&part.len()) && is_digits(part)) {
        return None;
    }
    let mut name = format!("GPT-{version}");
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        name.push(' ');
        name.push(part.as_bytes()[0].to_ascii_uppercase().into());
        name.push_str(&part[1..]);
    }
    Some(name)
}

/// A historical turn can name a model that no longer appears in any current catalog.
pub(crate) fn model_name(model: &ModelName) -> String {
    model.family_label()
}

fn is_digits(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_named_as_people_say_it_and_an_id_in_another_form_as_it_is() {
        let name = |id| model_name(&ModelName::named(id));
        assert_eq!(name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(name("claude-fable-5-2"), "Fable 5.2");
        assert_eq!(name("claude-haiku-4-5-20251001"), "Haiku 4.5", "without its date");
        assert_eq!(name("claude-opus-5-5[1m]"), "Opus 5.5");
        assert_eq!(name("claude-opus-4"), "Opus 4");
        assert_eq!(name("opus"), "Opus", "an alias");
        assert_eq!(name("claude-3-5-sonnet-20241022"), "claude-3-5-sonnet-20241022");
        assert_eq!(name("fake-model"), "fake-model");
        assert_eq!(name("claude-opus-5-preview"), "claude-opus-5-preview");
    }

    #[test]
    fn the_turn_names_gpt_versions_and_keeps_every_part_of_an_unrecognized_id() {
        let name = |id| turn_model_name(&ModelName::named(id));
        assert_eq!(name("gpt-6-luna"), "GPT-6 Luna");
        assert_eq!(name("gpt-6.2-sol"), "GPT-6.2 Sol");
        assert_eq!(name("gpt-6.2"), "GPT-6.2");
        assert_eq!(name("gpt-6.2-2026-10-01"), "gpt-6.2-2026-10-01");
    }
}
