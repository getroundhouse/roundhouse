//! Words that every part of the system writes the same way, so an agent and a person read one form wherever they're
//! written.

/// "a, b and c", or "a and b" for two. `None` for none.
pub fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    joined(names, "and")
}

/// "a, b or c", for a choice of one. `None` for none.
pub fn one_of<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    joined(names, "or")
}

fn joined<'a>(names: impl IntoIterator<Item = &'a str>, last_with: &str) -> Option<String> {
    let mut names: Vec<&str> = names.into_iter().collect();
    let last = names.pop()?;
    Some(if names.is_empty() { last.to_string() } else { format!("{} {last_with} {last}", names.join(", ")) })
}

#[cfg(test)]
mod tests {
    use super::{listed, one_of};

    #[test]
    fn a_list_is_joined_with_and_before_its_last() {
        assert_eq!(listed([]), None);
        assert_eq!(listed(["opus"]).as_deref(), Some("opus"));
        assert_eq!(listed(["opus", "sonnet"]).as_deref(), Some("opus and sonnet"));
        assert_eq!(listed(["opus", "sonnet", "haiku"]).as_deref(), Some("opus, sonnet and haiku"));
        assert_eq!(one_of(["web", "api", "notes"]).as_deref(), Some("web, api or notes"), "and a choice with or");
    }
}
