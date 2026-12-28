use crate::terminal::{Numbering, TerminalTextReply};

#[test]
fn copied_text_is_left_out_of_debug() {
    let copied = TerminalTextReply { numbering: Numbering::new(2), text: "s3cret".into(), rest: None, joins: false };

    assert!(!format!("{copied:?}").contains("s3cret"), "{copied:?}");
}
