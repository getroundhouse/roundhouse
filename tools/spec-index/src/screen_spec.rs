/// Where the spec has a screen, as the screen's gallery writes it. `chats.md` is a file that shows the picture.
/// `chats/tool-calls/web-calls.md#opened` is a rule the picture is of, by its slug, in a file that doesn't show it,
/// since a file shows only a few. `, unconfirmed` after the rule says the owner hasn't confirmed the picture.
#[derive(Debug, PartialEq, Eq)]
pub struct ScreenSpec<'a> {
    /// From `docs/spec/`.
    pub file: &'a str,
    pub rule: Option<Named<'a>>,
}

/// The rule a picture names.
#[derive(Debug, PartialEq, Eq)]
pub struct Named<'a> {
    pub slug: &'a str,
    pub unconfirmed: bool,
}

impl<'a> ScreenSpec<'a> {
    pub fn parse(spec: &'a str) -> Result<Self, String> {
        let Some((file, rule)) = spec.split_once('#') else { return Ok(ScreenSpec { file: spec, rule: None }) };
        let (slug, unconfirmed) = match rule.split_once(", ") {
            None => (rule, false),
            Some((slug, "unconfirmed")) => (slug, true),
            Some((_, word)) => {
                return Err(format!("only `unconfirmed` can follow the rule in \"{spec}\", not `{word}`"));
            }
        };
        if slug.is_empty() || slug.contains(|c: char| !(c.is_alphanumeric() || c == '-')) {
            return Err(format!("\"{slug}\" in \"{spec}\" isn't a rule's slug, such as `a-call-is-one-line`"));
        }
        Ok(ScreenSpec { file, rule: Some(Named { slug, unconfirmed }) })
    }
}

#[cfg(test)]
mod tests {
    use super::{Named, ScreenSpec};

    #[test]
    fn a_screen_s_spec_is_a_file_that_shows_the_picture_or_a_rule_the_picture_is_of() {
        let shown = ScreenSpec::parse("chats.md");
        let named = ScreenSpec::parse("chats/tool-calls/web-calls.md#opened");
        let unconfirmed = ScreenSpec::parse("chats/tool-calls/web-calls.md#opened, unconfirmed");

        let file = "chats/tool-calls/web-calls.md";
        assert_eq!(shown, Ok(ScreenSpec { file: "chats.md", rule: None }));
        assert_eq!(named, Ok(ScreenSpec { file, rule: Some(Named { slug: "opened", unconfirmed: false }) }));
        assert_eq!(unconfirmed, Ok(ScreenSpec { file, rule: Some(Named { slug: "opened", unconfirmed: true }) }));
    }

    #[test]
    fn one_that_names_no_rule_or_says_something_else_after_it_is_refused() {
        assert!(ScreenSpec::parse("chats.md#").unwrap_err().contains("isn't a rule's slug"));
        assert!(ScreenSpec::parse("chats.md#On its line").unwrap_err().contains("isn't a rule's slug"));
        assert!(ScreenSpec::parse("chats.md#opened, confirmed").unwrap_err().contains("only `unconfirmed`"));
    }
}
