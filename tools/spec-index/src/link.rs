use syn::parse::{Parse, ParseStream};
use syn::{Ident, LitStr, Token};

/// What `#[spec(…)]` says: the rule's file in `docs/spec/`, the slug of the rule's words in bold, and whether the test
/// holds a choice an agent made that the owner hasn't confirmed, as `docs/standards/who-decides.md` says.
pub struct Link {
    pub file: LitStr,
    pub rule: LitStr,
    pub unconfirmed: bool,
}

impl Parse for Link {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let file = input.parse()?;
        input.parse::<Token![,]>()?;
        let rule = input.parse()?;
        let mut unconfirmed = false;
        if input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let word: Ident = input.parse()?;
            if word != "unconfirmed" {
                return Err(syn::Error::new(word.span(), "only `unconfirmed` can follow the rule"));
            }
            unconfirmed = true;
            input.parse::<Option<Token![,]>>()?;
        }
        Ok(Link { file, rule, unconfirmed })
    }
}

#[cfg(test)]
mod tests {
    use super::Link;

    #[test]
    fn a_link_is_a_file_and_a_rule_and_says_whether_it_s_unconfirmed() {
        let link: Link = syn::parse_str(r#""chats.md", "a-call-is-one-line""#).unwrap();
        let unconfirmed: Link = syn::parse_str(r#""chats.md", "a-call-is-one-line", unconfirmed"#).unwrap();

        assert_eq!(
            (link.file.value(), link.rule.value(), link.unconfirmed),
            ("chats.md".into(), "a-call-is-one-line".into(), false)
        );
        assert!(unconfirmed.unconfirmed);
    }

    #[test]
    fn only_unconfirmed_can_follow_the_rule() {
        let error = syn::parse_str::<Link>(r#""chats.md", "a-call-is-one-line", confirmed"#).err().unwrap();

        assert!(error.to_string().contains("only `unconfirmed`"), "{error}");
    }
}
