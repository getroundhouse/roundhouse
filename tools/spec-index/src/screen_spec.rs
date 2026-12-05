/// Where the spec has a screen, as the screen's gallery writes it. `chats.md` is a file that shows the picture.
/// `chats/tool-calls/web-calls.md#opened` is a rule the picture is of, by its slug, in a file that doesn't show it,
/// since a file shows only a few. `, unconfirmed` after either says the owner hasn't confirmed the picture, which is
/// said here and not in the spec, since the spec's words are confirmed apart from its pictures.
#[derive(Debug, PartialEq, Eq)]
pub struct ScreenSpec<'a> {
    /// From `docs/spec/`.
    pub file: &'a str,
    /// The slug of the rule the picture names, where its file doesn't show it.
    pub rule: Option<&'a str>,
    pub unconfirmed: bool,
}

impl<'a> ScreenSpec<'a> {
    pub fn parse(spec: &'a str) -> Result<Self, String> {
        let (place, unconfirmed) = match spec.split_once(", ") {
            None => (spec, false),
            Some((place, "unconfirmed")) => (place, true),
            Some((_, word)) => {
                return Err(format!("only `unconfirmed` can follow the screen's place in \"{spec}\", not `{word}`"));
            }
        };
        let Some((file, slug)) = place.split_once('#') else {
            return Ok(ScreenSpec { file: place, rule: None, unconfirmed });
        };
        if slug.is_empty() || slug.contains(|c: char| !(c.is_alphanumeric() || c == '-')) {
            return Err(format!("\"{slug}\" in \"{spec}\" isn't a rule's slug, such as `a-call-is-one-line`"));
        }
        Ok(ScreenSpec { file, rule: Some(slug), unconfirmed })
    }
}

#[cfg(test)]
mod tests {
    use super::ScreenSpec;

    #[test]
    fn a_screen_s_spec_is_a_file_that_shows_the_picture_or_a_rule_the_picture_is_of_and_whether_it_s_confirmed() {
        let file = "chats/tool-calls/web-calls.md";
        let parsed = |spec| ScreenSpec::parse(spec).map(|spec| (spec.file, spec.rule, spec.unconfirmed));

        assert_eq!(parsed("chats.md"), Ok(("chats.md", None, false)));
        assert_eq!(parsed("chats.md, unconfirmed"), Ok(("chats.md", None, true)));
        assert_eq!(parsed("chats/tool-calls/web-calls.md#opened"), Ok((file, Some("opened"), false)));
        assert_eq!(parsed("chats/tool-calls/web-calls.md#opened, unconfirmed"), Ok((file, Some("opened"), true)));
    }

    #[test]
    fn one_that_names_no_rule_or_says_something_else_after_it_is_refused() {
        assert!(ScreenSpec::parse("chats.md#").unwrap_err().contains("isn't a rule's slug"));
        assert!(ScreenSpec::parse("chats.md#On its line").unwrap_err().contains("isn't a rule's slug"));
        assert!(ScreenSpec::parse("chats.md#opened, confirmed").unwrap_err().contains("only `unconfirmed`"));
        assert!(ScreenSpec::parse("chats.md, confirmed").unwrap_err().contains("only `unconfirmed`"));
    }
}
