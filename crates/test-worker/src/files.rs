use std::collections::{HashMap, HashSet};

use protocol::attachment::AttachmentBytes;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    ByteRange, ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileContents, FileDiff, FileDiffBody,
    FileOpened, FilePage, FilePages, FilePatched, FileRange, GitDiff, LineCounts, MAX_TEXT_BYTES, OpenedText, PageLine,
    TextHash, WorktreeFile, WorktreeFiles,
};

use crate::{WorkerReads, WorktreeTexts};

const PAGE_LINES: u32 = 256;

#[derive(Clone, Default)]
pub struct WorktreeFilesState {
    pub worktree: WorktreeFiles,
    pub worktree_folders: HashMap<String, WorktreeFiles>,
    pub worktree_files: HashMap<String, FileContents>,
    pub worktree_texts: WorktreeTexts,
    /// The worktree's files a read says git ignores.
    pub ignored_files: HashSet<String>,
    pub worktree_videos: HashMap<String, Vec<u8>>,
    pub base_files: HashMap<String, FileContents>,
    pub diff: Option<GitDiff>,
    pub setup_log: String,
    pub worker_reads: Option<WorkerReads>,
}

impl WorktreeFilesState {
    pub(crate) fn whole_diff(&self) -> GitDiff {
        self.diff.clone().unwrap_or_else(|| GitDiff {
            base_commit: CommitId::from("0000000"),
            patch: String::new(),
            truncated: false,
        })
    }

    pub(crate) fn summarize_changes(&self) -> ChangeSummary {
        self.diff.as_ref().map_or_else(|| ChangeSummary::new(CommitId::from("0000000"), Vec::new()), summary_of_diff)
    }

    pub(crate) fn diff_file(&self, file: String, untracked: bool, first_line: u32) -> Result<FileDiff, ApiError> {
        if let Some(reads) = &self.worker_reads {
            return reads.file_diff(ChangedFileAt { untracked, path: file }, first_line);
        }
        if let Some(diff) = &self.diff {
            return Ok(file_diff_of_diff(diff, &file));
        }
        WorkerReads::default().file_diff(ChangedFileAt { untracked, path: file }, first_line)
    }

    /// A folder git ignores whole is read as `worktree_folders` holds it, and any other the worktree's list holds a
    /// file in is read from that list, as a worker reads either.
    pub(crate) fn folder_read(&self, folder: &str) -> Result<WorktreeFiles, ApiError> {
        if let Some(read) = self.worktree_folders.get(folder) {
            return Ok(read.clone());
        }
        let (mut paths, mut folders) = (Vec::new(), Vec::new());
        for listed in self.worktree.paths.iter().chain(&self.worktree.folders) {
            let Some(rest) = listed.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/')) else { continue };
            match rest.split_once('/') {
                Some((child, _)) => folders.push(format!("{folder}/{child}")),
                None if self.worktree.folders.contains(listed) => folders.push(listed.clone()),
                None => paths.push(listed.clone()),
            }
        }
        if paths.is_empty() && folders.is_empty() && !self.worktree.folders.iter().any(|listed| listed == folder) {
            return Err(ApiError::new(ErrorCode::NotFound, "no such folder"));
        }
        folders.sort_unstable();
        folders.dedup();
        paths.sort_unstable();
        Ok(WorktreeFiles { paths, folders, truncated: false })
    }

    pub(crate) fn file_read(&self, path: &str) -> Result<WorktreeFile, ApiError> {
        let contents = if let Some(text) = self.worktree_texts.read(path)? {
            text
        } else {
            let missing = || ApiError::new(ErrorCode::NotFound, "no such file");
            self.worktree_texts.read_from_world(self.worktree_files.get(path).ok_or_else(missing)?.clone())
        };
        Ok(WorktreeFile { contents, ignored: self.ignored_files.contains(path) })
    }

    pub(crate) fn file_patch(&self, path: &str, hunks: &str, made_from: &TextHash) -> Result<FilePatched, ApiError> {
        self.worktree_texts.patch(path, hunks, made_from)
    }

    pub(crate) fn file_read_at(&self, path: &str) -> Result<FileContents, ApiError> {
        self.base_files.get(path).cloned().ok_or_else(|| ApiError::new(ErrorCode::NotFound, "not in the base"))
    }

    pub(crate) fn file_open_at(&self, path: &str) -> Result<FileOpened, ApiError> {
        let text = self.base_text(path)?;
        let lines = u32::try_from(text.lines().count()).unwrap_or(u32::MAX);
        let bytes = u64::try_from(text.len()).unwrap_or(u64::MAX);
        let pages = if bytes <= MAX_TEXT_BYTES {
            let page_numbers: Vec<u32> = (0..lines.div_ceil(PAGE_LINES)).collect();
            pages_of(text, PAGE_LINES, &page_numbers)
        } else {
            Vec::new()
        };
        Ok(FileOpened::Text(OpenedText { bytes, lines, page_lines: PAGE_LINES, pages }))
    }

    pub(crate) fn file_pages(&self, path: &str, page_lines: u32, pages: &[u32]) -> Result<FilePages, ApiError> {
        Ok(FilePages { pages: pages_of(self.base_text(path)?, page_lines, pages) })
    }

    pub(crate) fn file_read_range(&self, path: &str, start: u64, length: u32) -> Result<FileRange, ApiError> {
        let range = ByteRange::new(start, length)?;
        let data = self.worktree_videos.get(path).ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such file"))?;
        let file_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let within = range.within(file_bytes);
        let begin = usize::try_from(within.start).unwrap_or(usize::MAX);
        let end = usize::try_from(within.end).unwrap_or(usize::MAX);
        Ok(FileRange { start, data: AttachmentBytes::new(data[begin..end].to_vec()), file_bytes })
    }

    fn base_text(&self, path: &str) -> Result<&str, ApiError> {
        match self.base_files.get(path) {
            Some(FileContents::Text { text, .. }) => Ok(text),
            _ => Err(ApiError::new(ErrorCode::NotFound, "no text in the base")),
        }
    }
}

pub fn summary_of_diff(diff: &GitDiff) -> ChangeSummary {
    let files = files_of(&diff.patch)
        .into_iter()
        .map(|file| ChangedFile {
            path: file.path.to_string(),
            from: file.from.map(str::to_string),
            status: file.status,
            lines: file.lines,
            version: None,
            name_not_utf8: false,
        })
        .collect();
    ChangeSummary::new(diff.base_commit.clone(), files)
}

fn file_diff_of_diff(diff: &GitDiff, path: &str) -> FileDiff {
    let file = files_of(&diff.patch).into_iter().find(|file| file.path == path);
    let body = match file {
        Some(Patched { lines: None, .. }) => FileDiffBody::Binary,
        Some(file) => FileDiffBody::Patch { patch: file.patch, next_line: None },
        None => FileDiffBody::Unchanged,
    };
    FileDiff { base_commit: diff.base_commit.clone(), version: None, body }
}

struct Patched<'a> {
    path: &'a str,
    from: Option<&'a str>,
    status: ChangeStatus,
    lines: Option<LineCounts>,
    patch: String,
}

fn files_of(patch: &str) -> Vec<Patched<'_>> {
    let mut files: Vec<Patched<'_>> = Vec::new();
    for line in patch.split_inclusive('\n') {
        if let Some(names) = line.strip_prefix("diff --git a/") {
            let (from, to) = names.trim_end().split_once(" b/").unwrap_or((names.trim_end(), names.trim_end()));
            let from = (from != to).then_some(from);
            let status = if from.is_some() { ChangeStatus::Renamed } else { ChangeStatus::Modified };
            files.push(Patched { path: to, from, status, lines: Some(LineCounts::default()), patch: String::new() });
        }
        let Some(file) = files.last_mut() else { continue };
        file.patch.push_str(line);
        if line.starts_with("new file mode") {
            file.status = ChangeStatus::Added;
        } else if line.starts_with("deleted file mode") {
            file.status = ChangeStatus::Deleted;
        } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            file.lines = None;
        } else if let Some(lines) = file.lines.as_mut() {
            if line.starts_with('+') && !line.starts_with("+++") {
                lines.added += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                lines.removed += 1;
            }
        }
    }
    files
}

fn pages_of(text: &str, page_lines: u32, pages: &[u32]) -> Vec<FilePage> {
    let (lines, size): (Vec<&str>, usize) = (text.lines().collect(), usize::try_from(page_lines).unwrap_or(1));
    let page = |index: u32| {
        let first = usize::try_from(index).unwrap_or(0) * size;
        let lines = lines.get(first..(first + size).min(lines.len()))?;
        let lines = lines.iter().map(|line| PageLine { text: (*line).to_string(), cut: None }).collect();
        Some(FilePage { index, lines })
    };
    pages.iter().filter_map(|index| page(*index)).collect()
}
