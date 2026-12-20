//! A hunk's lines are taken by the counts its `@@` line gives, so a removed line that reads like a header, such as
//! `--- a/x` from removing `-- a/x`, stays a line.
//!
//! A hunk with no line before its changes is taken to start the text, and one with none after them to end it, as a diff
//! with context gives such a hunk only there. So a hunk of a diff made with none, as `git diff -U0` makes, is refused
//! unless it's at the first line and the last hunk, and then applies only where it's the whole text.

use protocol::client::{ApiError, ErrorCode};

use crate::hunk::{Hunk, Kind, Line, Patch, Side};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("line {line} of the patch: {problem}")]
pub struct Malformed {
    /// From 1.
    pub line: usize,
    pub problem: Problem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("only git's `diff --git`, `index`, `---` and `+++` lines come before the first hunk")]
    NotAHeader,
    #[error("a hunk's `@@` line can't be read")]
    HunkHeader,
    #[error("a hunk ends before the lines it counts")]
    ShortHunk,
    #[error("a line doesn't end with a line ending")]
    Unended,
    #[error("a line said to have no line ending isn't the last of its text")]
    EndBeforeTheEnd,
    #[error("a hunk changes no line")]
    NoChange,
    #[error("a hunk starts before the one above it ends")]
    Unordered,
    #[error("a hunk with no line before its changes doesn't start at the text's first line")]
    NoLineBefore,
    #[error("a hunk with no line after its changes, which ends the text, isn't the last")]
    NoLineAfter,
    #[error("there's no hunk")]
    NoHunks,
}

impl From<Malformed> for ApiError {
    fn from(e: Malformed) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, e.to_string())
    }
}

/// What may come before the first hunk of one file's diff as git writes it. They're passed over, since the request
/// names the file.
const HEADERS: [&str; 4] = ["diff --git ", "index ", "--- ", "+++ "];

impl Patch {
    pub fn read(patch: &str) -> Result<Self, Malformed> {
        let lines: Vec<&str> = patch.split_inclusive('\n').collect();
        let mut at = lines.iter().take_while(|line| !line.starts_with("@@")).count();
        if let Some(header) = lines[..at].iter().position(|line| !HEADERS.iter().any(|h| line.starts_with(h))) {
            return Err(Malformed { line: header + 1, problem: Problem::NotAHeader });
        }
        let mut hunks: Vec<Hunk> = Vec::new();
        while at < lines.len() {
            let (hunk, next) = hunk(&lines, at)?;
            let fail = |problem| Err(Malformed { line: at + 1, problem });
            match hunks.last() {
                Some(last) if last.ends_the_text() => return fail(Problem::NoLineAfter),
                Some(last) if hunk.old_at < last.old_end() => return fail(Problem::Unordered),
                Some(_) | None => {}
            }
            if hunk.starts_the_text() && hunk.old_at != 0 {
                return fail(Problem::NoLineBefore);
            }
            hunks.push(hunk);
            at = next;
        }
        if hunks.is_empty() {
            return Err(Malformed { line: lines.len().max(1), problem: Problem::NoHunks });
        }
        let patch = Patch { hunks };
        if !patch.ends_only_at_the_end(Side::Old) || !patch.ends_only_at_the_end(Side::New) {
            return Err(Malformed { line: lines.len(), problem: Problem::EndBeforeTheEnd });
        }
        Ok(patch)
    }

    fn ends_only_at_the_end(&self, side: Side) -> bool {
        let sides: Vec<Vec<&str>> = self.hunks.iter().map(|hunk| hunk.side(side)).collect();
        let mut lines = sides.iter().flatten();
        lines.next_back();
        lines.all(|line| line.ends_with('\n'))
    }
}

/// The hunk whose `@@` line is `lines[at]`, and where the next starts.
fn hunk(lines: &[&str], at: usize) -> Result<(Hunk, usize), Malformed> {
    let fail = |problem| Malformed { line: at + 1, problem };
    let ((old_start, old_count), (_, new_count)) = header(lines[at]).ok_or(fail(Problem::HunkHeader))?;
    // A side with no lines names the line before where they'd be.
    let old_at = if old_count == 0 { Some(old_start) } else { old_start.checked_sub(1) };
    let old_at = old_at.ok_or(fail(Problem::HunkHeader))?;
    let (taken, next) = body(lines, at + 1, old_count, new_count)?;
    if taken.iter().all(|line| line.kind == Kind::Same) {
        return Err(fail(Problem::NoChange));
    }
    Ok((Hunk { old_at, lines: taken }, next))
}

/// The lines from `lines[at]` that make up `old_count` lines of the old side and `new_count` of the new, and where
/// they end.
fn body(lines: &[&str], mut at: usize, old_count: usize, new_count: usize) -> Result<(Vec<Line>, usize), Malformed> {
    let fail = |at: usize, problem| Malformed { line: at + 1, problem };
    let (mut old_left, mut new_left) = (old_count, new_count);
    let mut taken: Vec<Line> = Vec::new();
    while let Some(line) = lines.get(at) {
        let marks_the_end = line.starts_with('\\');
        if old_left == 0 && new_left == 0 && !marks_the_end {
            break;
        }
        if !line.ends_with('\n') {
            return Err(fail(at, Problem::Unended));
        }
        let kind = match line.as_bytes().first() {
            Some(b' ') => Kind::Same,
            Some(b'-') => Kind::Removed,
            Some(b'+') => Kind::Added,
            Some(b'\\') => {
                // `\ No newline at end of file`, in whatever words git was set to, after the line it's about.
                let last = taken.last_mut().filter(|last| last.text.ends_with('\n'));
                last.ok_or(fail(at, Problem::ShortHunk))?.text.pop();
                at += 1;
                continue;
            }
            _ => return Err(fail(at, Problem::ShortHunk)),
        };
        let short = fail(at, Problem::ShortHunk);
        if kind != Kind::Added {
            old_left = old_left.checked_sub(1).ok_or(short)?;
        }
        if kind != Kind::Removed {
            new_left = new_left.checked_sub(1).ok_or(short)?;
        }
        // After a byte that's a whole character.
        taken.push(Line { kind, text: line[1..].to_string() });
        at += 1;
    }
    if old_left > 0 || new_left > 0 {
        return Err(fail(at, Problem::ShortHunk));
    }
    Ok((taken, at))
}

/// Each side's start and count. A count left out is one.
fn header(line: &str) -> Option<((usize, usize), (usize, usize))> {
    let ranges = line.strip_prefix("@@ -")?.split(" @@").next()?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |value: &str| {
        let (start, count) = value.split_once(',').unwrap_or((value, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    Some((range(old)?, range(new)?))
}
