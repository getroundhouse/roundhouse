use protocol::capability::calls::CallOutput;

pub struct ReadFile<'a> {
    pub path: &'a str,
    /// `None` reads from the top.
    pub lines: Option<&'a protocol::capability::calls::call::LineRange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteFile<'a> {
    pub path: &'a str,
    /// All of what the file holds afterwards.
    pub content: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditFile<'a> {
    pub path: &'a str,
    /// Each edit's old and new text, in order.
    pub edits: Vec<(&'a str, &'a str)>,
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(path)
}

pub fn lines(output: &CallOutput) -> Vec<(u32, &str)> {
    let CallOutput::Lines(lines) = output else { return Vec::new() };
    (lines.first..).zip(lines.lines.iter().map(String::as_str)).collect()
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::call::{Edit, Replace, Replaces};
    use protocol::capability::calls::output::Lines;
    use protocol::capability::calls::{Call, CallOutput};

    use super::super::{Recorded, ToolCall};
    use super::{file_name, lines};

    #[spec_link::spec("chats/tool-calls/file-calls.md", "opened")]
    #[test]
    fn a_read_s_lines_are_numbered_from_where_it_started() {
        let read = CallOutput::Lines(Lines { first: 28, lines: vec!["a".into(), "b".into()], total: None });
        let printed = CallOutput::Words { text: "    28\ta".into() };

        assert_eq!(lines(&read), [(28, "a"), (29, "b")]);
        assert!(lines(&printed).is_empty(), "only a read's lines have numbers");
    }

    #[spec_link::spec("chats/tool-calls/file-calls.md", "opened")]
    #[test]
    fn several_edits_to_one_file_are_kept_in_order() {
        let replace = |old: &str, new: &str| Replace { old: old.into(), new: new.into(), replaces: Replaces::One };
        let call = Call::Edit(Edit { path: "/w/a.rs".into(), edits: vec![replace("a", "b"), replace("c", "d")] });

        let ToolCall::Edit(edit) = ToolCall::read(Recorded::Typed(&call)) else { panic!("not drawn as an edit") };

        assert_eq!(edit.edits, [("a", "b"), ("c", "d")]);
    }

    #[spec_link::spec("chats/tool-calls/file-calls.md", "on-its-line")]
    #[test]
    fn a_file_is_named_by_its_last_part() {
        assert_eq!(file_name("/workspaces/aspen/src/signal.rs"), "signal.rs");
        assert_eq!(file_name("/workspaces/aspen/src/"), "src");
    }
}
