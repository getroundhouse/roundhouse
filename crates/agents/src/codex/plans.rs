use std::io::{self, Write as _};
use std::path::Path;

use protocol::model::SessionId;

use super::running::Shared;
use crate::ContextFolder;

/// Codex plans in a read-only sandbox. Its completed plan item gives us the whole document.
pub(super) struct Plan {
    pub(super) text: String,
    pub(super) file: String,
}

impl Plan {
    pub(super) async fn save(shared: &Shared, text: String) -> io::Result<Self> {
        let (cwd, chat) = {
            let opened = shared.opened.lock();
            let opened = opened.as_ref().ok_or_else(|| io::Error::other("No Codex chat is open"))?;
            (opened.cwd.clone(), opened.session_id.clone())
        };
        tokio::task::spawn_blocking(move || Self::write(Path::new(&cwd), &chat, text))
            .await
            .map_err(io::Error::other)?
    }

    fn write(worktree: &Path, chat: &SessionId, text: String) -> io::Result<Self> {
        let chat = chat.as_str();
        if chat.is_empty() || !chat.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
            return Err(io::Error::other("Invalid chat ID for a plan file"));
        }
        let dir = ContextFolder::Plans.make(worktree)?;
        let name = format!("codex-{chat}.md");
        let file = format!("{}/{name}", ContextFolder::Plans.path());
        // Replace the previous revision only after the whole plan has been written.
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        tmp.write_all(text.as_bytes())?;
        tmp.persist(dir.join(name)).map_err(|e| io::Error::new(e.error.kind(), format!("{file}: {}", e.error)))?;
        Ok(Self { text, file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_in_one_worktree_keep_separate_plans_and_cannot_name_another_folder() {
        let dir = tempfile::tempdir().unwrap();
        let save = |chat: &str, text: &str| Plan::write(dir.path(), &chat.into(), text.into());
        let first = save("first", "One").unwrap();
        let second = save("second", "Two").unwrap();
        assert!(save("bad/../../other", "Elsewhere").is_err());
        assert_eq!(std::fs::read_to_string(dir.path().join(first.file)).unwrap(), "One");
        assert_eq!(std::fs::read_to_string(dir.path().join(second.file)).unwrap(), "Two");
    }

    #[cfg(unix)]
    #[test]
    fn plans_cannot_be_redirected_outside_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let context = ContextFolder::Context.make(dir.path()).unwrap();
        std::os::unix::fs::symlink(other.path(), context.join("plans")).unwrap();
        assert!(Plan::write(dir.path(), &"chat".into(), "Private".into()).is_err());
        assert_eq!(std::fs::read_dir(other.path()).unwrap().count(), 0);
    }
}
