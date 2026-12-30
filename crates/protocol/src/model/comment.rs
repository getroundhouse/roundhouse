use serde::{Deserialize, Serialize};

use super::{CommentId, Rev, WorkspaceId};

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiffSide {
    #[n(1)]
    Old,
    #[n(2)]
    New,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// Inclusive line numbers in one version of the file.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSpan {
    #[n(1)]
    pub first: u32,
    #[n(2)]
    pub last: u32,
}

impl LineSpan {
    pub fn contains(self, line: u32) -> bool {
        (self.first..=self.last).contains(&line)
    }
}

impl std::fmt::Display for LineSpan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.first == self.last { write!(f, "{}", self.first) } else { write!(f, "{}–{}", self.first, self.last) }
    }
}

/// The lines above a comment. The comment's own side and line still place the box below
/// the last row, even when an upward drag crossed a replacement.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommentRange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub old: Option<LineSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub new: Option<LineSpan>,
    /// A range that includes unchanged lines can't call every line added or removed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(3)]
    pub context: bool,
}

impl CommentRange {
    pub fn on(self, side: DiffSide) -> Option<LineSpan> {
        match side {
            DiffSide::Old => self.old,
            DiffSide::New => self.new,
            DiffSide::Unknown => None,
        }
    }

    pub fn label(self) -> String {
        match (self.old, self.new) {
            (Some(old), Some(new)) if self.context => format!("Old {old} · New {new}"),
            (Some(old), Some(new)) => format!("Removed {old} · Added {new}"),
            (Some(old), None) if self.context => format!("Old lines {old}"),
            (Some(old), None) => format!("Removed lines {old}"),
            (None, Some(new)) => format!("Lines {new}"),
            (None, None) => String::new(),
        }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DiffComment {
    #[n(1)]
    pub id: CommentId,
    #[n(2)]
    pub workspace_id: WorkspaceId,
    #[n(3)]
    pub path: String,
    #[n(4)]
    pub side: DiffSide,
    #[n(5)]
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub range: Option<CommentRange>,
    #[n(7)]
    pub text: String,
    #[n(8)]
    pub created_at_ms: i64,
    #[n(9)]
    pub rev: Rev,
}

impl DiffComment {
    /// The order a hub lists comments in, and a client shows a workspace's.
    pub fn oldest_first(&self, other: &DiffComment) -> std::cmp::Ordering {
        (self.created_at_ms, &self.id).cmp(&(other.created_at_ms, &other.id))
    }

    pub fn for_agent(&self) -> String {
        if let Some(range) = self.range {
            if let (None, Some(LineSpan { first, last })) = (range.old, range.new) {
                return format!("`{}:{first}-{last}`: {}", self.path, self.text);
            }
            return format!("`{}` ({}): {}", self.path, range.label(), self.text);
        }
        let side = match self.side {
            DiffSide::Old => " (a removed line)",
            DiffSide::New | DiffSide::Unknown => "",
        };
        format!("`{}:{}`{side}: {}", self.path, self.line, self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::{DiffComment, DiffSide};

    fn comment(path: &str, side: DiffSide, line: u32, text: &str) -> DiffComment {
        DiffComment {
            id: "c".into(),
            workspace_id: "w".into(),
            path: path.into(),
            side,
            line,
            range: None,
            text: text.into(),
            created_at_ms: 0,
            rev: super::Rev::default(),
        }
    }

    #[test]
    fn an_agent_reads_where_a_comment_is_and_whether_its_line_was_removed() {
        let added = comment("src/a.rs", DiffSide::New, 12, "Rename this");
        let removed = comment("src/b.rs", DiffSide::Old, 3, "Why remove this?");

        assert_eq!(added.for_agent(), "`src/a.rs:12`: Rename this");
        assert_eq!(removed.for_agent(), "`src/b.rs:3` (a removed line): Why remove this?");
    }

    #[test]
    fn chat_links_to_current_lines_and_identifies_removed_lines() {
        use super::{CommentRange, LineSpan};

        let lines = Some(LineSpan { first: 23, last: 27 });
        let mut added = comment("src/a.rs", DiffSide::New, 27, "Rename this");
        added.range = Some(CommentRange { old: None, new: lines, context: false });
        let mut removed = comment("src/a.rs", DiffSide::Old, 27, "Why remove this?");
        removed.range = Some(CommentRange { old: lines, new: None, context: false });

        assert_eq!(added.for_agent(), "`src/a.rs:23-27`: Rename this");
        assert_eq!(removed.for_agent(), "`src/a.rs` (Removed lines 23–27): Why remove this?");
    }
}
