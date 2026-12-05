/// `text` as an anchor: its words in lower case, joined by hyphens, with everything between them dropped. So a rule
/// that starts "**A command's title is what the agent said it's doing,**" is
/// `a-command-s-title-is-what-the-agent-said-it-s-doing`.
pub fn slug(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join("-")
}
