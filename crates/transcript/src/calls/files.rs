use protocol::capability::calls::CallOutput;
use protocol::capability::calls::call::{CellEdit, NotebookEdit};
#[cfg(feature = "find")]
use protocol::capability::calls::call::{Edit, Write};
#[cfg(feature = "find")]
use protocol::event::Hunk;

use super::Answer;
#[cfg(feature = "find")]
use super::diff;
use super::lines::{Mark, NumberedLine, Section};

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(path)
}

pub fn lines(output: &CallOutput) -> Vec<(u32, &str)> {
    let CallOutput::Lines(lines) = output else { return Vec::new() };
    (lines.first..).zip(lines.lines.iter().map(String::as_str)).collect()
}

pub struct Read<'a, Image> {
    pub lines: Vec<(u32, &'a str)>,
    pub images: &'a [Image],
    /// A read with nothing to show opens to nothing, as one of an image recorded before the hub kept a tool's images
    /// does. A failure is shown under the line.
    pub text: Option<&'a str>,
}

impl<'a, Image> Read<'a, Image> {
    pub fn of(answer: Option<&'a Answer<'_, Image>>) -> Self {
        let success = answer.and_then(Answer::success);
        // What has no numbers, such as what a command that only reads printed, shows as it came.
        let lines = answer.filter(|answer| answer.success().is_some()).map_or_default(|answer| lines(answer.output()));
        let images = answer.map_or_default(Answer::images);
        let text = success.filter(|text| lines.is_empty() && !text.trim().is_empty());
        Self { lines, images, text }
    }

    /// The path heads the numbered lines and images, even when the card is closed during Find.
    pub fn has_label(&self) -> bool {
        !self.lines.is_empty() || !self.images.is_empty()
    }

    pub fn section(&self) -> Section {
        self.lines.iter().map(|(number, text)| NumberedLine::same(*number, text)).collect()
    }
}

#[cfg(feature = "find")]
pub fn written(file: &Write, hunks: Option<&[Hunk]>) -> Vec<Section> {
    hunks.map_or_else(|| vec![whole(&file.content)], diff::from_hunks)
}

#[cfg(feature = "find")]
pub fn edited(file: &Edit, hunks: Option<&[Hunk]>) -> Vec<Section> {
    hunks
        .map_or_else(|| file.edits.iter().map(|edit| diff::from_text(&edit.old, &edit.new)).collect(), diff::from_hunks)
}

pub(super) fn whole(content: &str) -> Section {
    (1..).zip(content.lines()).map(|(number, text)| NumberedLine::new(Mark::Added, Some(number), text)).collect()
}

pub fn source(edit: &NotebookEdit) -> Vec<Section> {
    match edit.does {
        CellEdit::Delete => Vec::new(),
        CellEdit::Replace | CellEdit::InsertAfter | CellEdit::Unknown if edit.source.is_empty() => Vec::new(),
        CellEdit::Replace | CellEdit::InsertAfter | CellEdit::Unknown => vec![whole(&edit.source)],
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::CallOutput;
    #[cfg(feature = "find")]
    use protocol::capability::calls::call::{Edit, Replace, Replaces};
    use protocol::capability::calls::output::Lines;

    use super::{file_name, lines};

    #[test]
    fn a_read_s_lines_are_numbered_from_where_it_started() {
        let read = CallOutput::Lines(Lines { first: 28, lines: vec!["a".into(), "b".into()], total: None });
        let printed = CallOutput::Words { text: "    28\ta".into() };

        assert_eq!(lines(&read), [(28, "a"), (29, "b")]);
        assert!(lines(&printed).is_empty(), "only a read's lines have numbers");
    }

    #[cfg(feature = "find")]
    #[test]
    fn several_edits_to_one_file_are_kept_in_order() {
        let replace = |old: &str, new: &str| Replace { old: old.into(), new: new.into(), replaces: Replaces::One };
        let edit = Edit { path: "/w/a.rs".into(), edits: vec![replace("a", "b"), replace("c", "d")] };
        let sections = super::edited(&edit, None);
        let text = |i: usize| sections[i].iter().map(|line| line.text.as_str()).collect::<Vec<_>>();
        assert_eq!(text(0), ["a", "b"]);
        assert_eq!(text(1), ["c", "d"]);
    }

    #[test]
    fn a_file_is_named_by_its_last_part() {
        assert_eq!(file_name("/workspaces/aspen/src/signal.rs"), "signal.rs");
        assert_eq!(file_name("/workspaces/aspen/src/"), "src");
    }
}
