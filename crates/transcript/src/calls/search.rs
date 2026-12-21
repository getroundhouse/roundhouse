use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{self, FoundLine};

use super::count;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looks {
    InFiles,
    ForNames,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Found<'a> {
    Lines(Vec<FileLines<'a>>),
    Files(&'a [String]),
    Nothing,
    /// How many matches, in how many files, without the matches themselves.
    Count {
        matches: u64,
        files: u64,
    },
    /// Anything else, such as matches with lines of context around them, kept as it came.
    Raw(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct FileLines<'a> {
    pub path: &'a str,
    pub lines: Vec<(u32, &'a str)>,
}

impl Looks {
    pub fn title(self) -> &'static str {
        match self {
            Looks::InFiles => "Search",
            Looks::ForNames => "Find files",
        }
    }
}

impl<'a> Found<'a> {
    pub fn of(text: &'a str, output: &'a CallOutput) -> Self {
        match output {
            CallOutput::Found(output::Found::Lines { lines, .. }) => Self::lines(lines),
            CallOutput::Found(output::Found::Files(paths)) | CallOutput::Paths(paths) if paths.paths.is_empty() => {
                Found::Nothing
            }
            CallOutput::Found(output::Found::Files(paths)) | CallOutput::Paths(paths) => Found::Files(&paths.paths),
            CallOutput::Found(output::Found::Count { matches: 0, .. }) => Found::Nothing,
            CallOutput::Found(output::Found::Count { matches, files }) => {
                Found::Count { matches: *matches, files: *files }
            }
            CallOutput::Command(_) => Self::printed(text),
            // Words, as matches with lines around them are recorded, or what this build doesn't know.
            CallOutput::Found(output::Found::Unknown)
            | CallOutput::Lines(_)
            | CallOutput::Image { .. }
            | CallOutput::Document { .. }
            | CallOutput::Changed { .. }
            | CallOutput::Page { .. }
            | CallOutput::WebResults { .. }
            | CallOutput::Report { .. }
            | CallOutput::Mcp { .. }
            | CallOutput::Words { .. }
            | CallOutput::Encrypted
            | CallOutput::Backgrounded { .. }
            | CallOutput::Unknown => {
                if text.trim().is_empty() {
                    Found::Nothing
                } else {
                    Found::Raw(text)
                }
            }
        }
    }

    fn lines(lines: &'a [FoundLine]) -> Self {
        Self::grouped(lines.iter().map(|line| (line.path.as_str(), line.line, line.text.as_str())))
    }

    /// Groups consecutive lines of one file, in the order they came.
    fn grouped(matches: impl IntoIterator<Item = (&'a str, u32, &'a str)>) -> Self {
        let mut files: Vec<FileLines> = Vec::new();
        for (path, number, line) in matches {
            match files.last_mut() {
                Some(file) if file.path == path => file.lines.push((number, line)),
                _ => files.push(FileLines { path, lines: vec![(number, line)] }),
            }
        }
        if files.is_empty() { Found::Nothing } else { Found::Lines(files) }
    }

    fn printed(text: &'a str) -> Self {
        let lines = said(text);
        if lines.is_empty() {
            return Found::Nothing;
        }
        let matched: Option<Vec<_>> = lines.iter().map(|line| matched_line(line)).collect();
        matched.map_or(Found::Raw(text), Self::grouped)
    }

    pub fn summary(&self) -> String {
        match self {
            Found::Lines(files) => matches_in(files.iter().map(|file| file.lines.len()).sum(), files.len()),
            Found::Files(files) => count(files.len(), "file", "files"),
            Found::Nothing => "Nothing found".to_string(),
            Found::Count { matches, files } => {
                let size = |n: &u64| usize::try_from(*n).unwrap_or(usize::MAX);
                matches_in(size(matches), size(files))
            }
            Found::Raw(text) => count(text.lines().count(), "line", "lines"),
        }
    }
}

fn matches_in(matches: usize, files: usize) -> String {
    format!("{} in {}", count(matches, "match", "matches"), count(files, "file", "files"))
}

fn said(text: &str) -> Vec<&str> {
    text.lines().map(str::trim_end).filter(|line| !line.is_empty()).collect()
}

/// `path:number:text`, as ripgrep prints a match.
fn matched_line(line: &str) -> Option<(&str, u32, &str)> {
    let (path, rest) = line.split_once(':')?;
    let (number, text) = rest.split_once(':')?;
    Some((path, number.parse().ok()?, text))
}

/// More files than are worth listing in a block.
const LISTED_FILES: usize = 200;

pub fn numbered(file: &FileLines) -> Vec<super::lines::NumberedLine> {
    file.lines.iter().map(|(number, text)| super::lines::NumberedLine::same(*number, text)).collect()
}

pub fn listed(found: &Found) -> Option<String> {
    match found {
        Found::Files(files) => Some(files[..files.len().min(LISTED_FILES)].join("\n")),
        Found::Raw(text) => Some((*text).to_string()),
        Found::Lines(_) | Found::Count { .. } | Found::Nothing => None,
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::CallOutput;
    use protocol::capability::calls::output::{self, Ended, FoundLine, Paths};
    use protocol::fixtures;

    use super::super::typed;
    use super::{FileLines, Found};

    fn found(output: &CallOutput, expected: &Found, summary: Option<&str>) {
        let text = typed::output(output);
        let found = Found::of(&text, output);
        assert_eq!(&found, expected, "{output:?}");
        if let Some(summary) = summary {
            assert_eq!(found.summary(), summary);
        }
    }

    #[test]
    fn a_typed_search_says_what_it_found_file_by_file() {
        let line = |path: &str, line, text: &str| FoundLine { path: path.into(), line, text: text.into() };
        let lines =
            vec![line("src/a.rs", 3, "fn a() {"), line("src/a.rs", 9, "fn b() {"), line("src/c.rs", 1, "fn c() {")];
        let grouped = Found::Lines(vec![
            FileLines { path: "src/a.rs", lines: vec![(3, "fn a() {"), (9, "fn b() {")] },
            FileLines { path: "src/c.rs", lines: vec![(1, "fn c() {")] },
        ]);

        found(
            &CallOutput::Found(output::Found::Lines { lines, truncated: false }),
            &grouped,
            Some("3 matches in 2 files"),
        );
        found(&CallOutput::Found(output::Found::Lines { lines: Vec::new(), truncated: false }), &Found::Nothing, None);
    }

    #[test]
    fn a_typed_search_s_files_or_count_are_what_it_found() {
        let paths =
            |paths: &[&str]| Paths { paths: paths.iter().map(|path| (*path).into()).collect(), truncated: false };

        found(
            &CallOutput::Found(output::Found::Files(paths(&["a.rs", "b.rs"]))),
            &Found::Files(&["a.rs".into(), "b.rs".into()]),
            None,
        );
        found(&CallOutput::Paths(paths(&["src/a.rs"])), &Found::Files(&["src/a.rs".into()]), Some("1 file"));
        found(&CallOutput::Paths(paths(&[])), &Found::Nothing, None);
        let counted = Found::Count { matches: 3, files: 2 };
        found(
            &CallOutput::Found(output::Found::Count { matches: 3, files: 2 }),
            &counted,
            Some("3 matches in 2 files"),
        );
        found(&CallOutput::Found(output::Found::Count { matches: 0, files: 0 }), &Found::Nothing, None);
    }

    #[test]
    fn a_typed_search_said_in_words_is_kept_as_it_came() {
        let context = "src/a.rs:10:let a = 1;\nsrc/a.rs-11-let b = 2;";

        found(&CallOutput::Words { text: context.into() }, &Found::Raw(context), Some("2 lines"));
        found(&CallOutput::Words { text: "\n".into() }, &Found::Nothing, None);
    }

    /// Anything else stays as it came, even a list of files or "No matches found".
    #[test]
    fn what_a_command_that_only_searches_printed_is_read_as_ripgrep_prints_it() {
        let printed = |text: &str| fixtures::command_output(text, Some(0), Ended::Exited);
        let matched = vec![FileLines { path: "src/a.rs", lines: vec![(3, "fn a() {")] }];

        found(&printed("src/a.rs:3:fn a() {\n"), &Found::Lines(matched), None);
        found(&printed("/w/a.rs\n/w/b.rs\n"), &Found::Raw("/w/a.rs\n/w/b.rs\n"), Some("2 lines"));
        found(&printed("No matches found\n"), &Found::Raw("No matches found\n"), None);
        found(&printed("src/a.rs:fn a() {\n"), &Found::Raw("src/a.rs:fn a() {\n"), None);
        found(&printed(""), &Found::Nothing, None);
    }
}
